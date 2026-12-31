//! The one lock of an instance's secrets (OpenSpec changes `env-secrets`,
//! decision 2, and `secrets-unlock-on-request`): its state, the events
//! that move it and the effects each move asks of the shell ([`step`]),
//! and how the store's answers read to it ([`unlock_event`],
//! [`check_events`], [`after_read`]).
//!
//! A prompt follows only the person's ask: [`LockEvent::UnlockAsked`]
//! while the locked store is known to hold a Brindle secret, or
//! [`LockEvent::FirstSecretAsked`] (the Secrets section's Save) while it is
//! known to hold none. An ask made before that is known checks first, and
//! the check's answer then prompts or not. Starts read the store without a
//! prompt ([`read_plan`]), and wait for the person's Unlock when it is
//! locked and holds a secret ([`super::plan::gate`]).
//! No other route leads to [`Effect::Prompt`], and the tests pin that.
//!
//! Whether the store holds a Brindle secret is [`held_of`] (review S5): a
//! listing says, where one can't prompt; a locked Linux keyring is never
//! searched, so the flag the last listing saved says, else whether the
//! config maps a secret, else it is [`Held::Unknown`], which holds no
//! start and offers no Unlock.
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

/// Whether the store holds any Brindle secret, as the last check without a
/// prompt found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// Not checked yet: a run's start, or a write that found the store
    /// locked, until the check it asks for answers. Nothing prompts on it.
    Unknown,
    /// It holds none: no start waits, Unlock isn't offered, and only the
    /// first secret's Save prompts.
    Empty,
    /// It holds at least one: a locked store holds the starts that want one
    /// and offers Unlock.
    Secrets,
}

impl Held {
    /// What a check that found the store holding a Brindle secret, or not,
    /// knows.
    pub fn of(holds_secrets: bool) -> Self {
        if holds_secrets { Self::Secrets } else { Self::Empty }
    }

    /// What is known once a check found `found`: a check that couldn't
    /// tell keeps what was known before.
    fn learned(self, found: Held) -> Held {
        match found {
            Held::Unknown => self,
            Held::Empty | Held::Secrets => found,
        }
    }
}

/// What a look at the store without a prompt saw of whether it holds a
/// Brindle secret (review S5). A locked store is never searched where a
/// search could prompt (Linux, where a provider may answer `SearchItems`
/// with its own unlock dialog): it is only seen locked, with the flag the
/// last listing of the open store saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// The store was listed (open, or a platform that lists a locked store
    /// without a prompt), holding a Brindle secret or not.
    Listed { holds_secrets: bool },
    /// The store was locked and not listed; the saved flag, if any.
    Locked { flag: Option<bool> },
}

/// Whether the store holds a Brindle secret, from what a look `seen`: the
/// listing; else the saved flag; else, when the config maps any secret
/// (`config_maps`), as if one is held; else not known, which holds no
/// start and offers no Unlock (review S5).
pub fn held_of(seen: Seen, config_maps: bool) -> Held {
    match seen {
        Seen::Listed { holds_secrets } | Seen::Locked { flag: Some(holds_secrets) } => Held::of(holds_secrets),
        Seen::Locked { flag: None } if config_maps => Held::Secrets,
        Seen::Locked { flag: None } => Held::Unknown,
    }
}

/// The lock's state. `held` is whether the store holds any Brindle secret
/// ([`Held`]): while it holds none, or that isn't known yet, no start waits
/// for an unlock and Unlock isn't offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockState {
    /// No unlock yet in this run, since the workstation locked, since a
    /// prompt was dismissed or failed, or since a read found the store
    /// locked. Starts read the store without a prompt, and wait for the
    /// person's Unlock while it stays locked and holds a secret. `failed`
    /// is why the last unlock failed, if it did (a dismissed one says
    /// nothing), for a waiting zone's cover.
    Locked { held: Held, failed: Option<String> },
    /// The person asked for an unlock, and its prompt shows.
    Unlocking { held: Held },
    Unlocked { held: Held },
    Unavailable(Unavailable),
    /// The store wasn't there for a reason that can pass, and the person
    /// asked for an unlock: a check without a prompt runs, and a store it
    /// finds holding a Brindle secret is then unlocked.
    Finding(Unavailable),
    /// The Secrets section's Save came while the store was locked and it
    /// wasn't known yet whether it holds a Brindle secret: a check without
    /// a prompt runs, and the first secret's prompt shows only if it finds
    /// none.
    CheckingFirst,
}

/// What a start's read without a prompt found ([`after_read`]), or a write
/// ([`after_write`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadFound {
    /// The store was open.
    Open,
    /// The store was locked; and whether it holds any Brindle secret.
    Locked { held: Held },
    /// There is no store.
    NoStore(Unavailable),
}

/// What happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockEvent {
    /// The person asked for an unlock: a waiting zone's Unlock, the
    /// palette's Unlock Secrets, or the Secrets section's Unlock. It
    /// prompts only while the locked store is known to hold a Brindle
    /// secret, and checks first while that isn't known.
    UnlockAsked,
    /// The person saved a secret in the Secrets section while the store
    /// was locked and held none, or wasn't known to hold one: it prompts
    /// only once the store is known to hold none (the first secret's Save,
    /// the one write that prompts), and checks first while that isn't
    /// known.
    FirstSecretAsked,
    UnlockSucceeded,
    UnlockFailed(UnlockFailure),
    /// The store isn't there, found when it was checked or when an unlock
    /// tried it.
    NoStore(Unavailable),
    /// A check without a prompt found the store, holding a Brindle secret
    /// or not, or (a locked store with no saved flag and no secret mapped,
    /// [`held_of`]) without telling which.
    HoldsSecrets(Held),
    /// The settings' Secrets section opened, or a secret was set or
    /// deleted: check again, without a prompt, for the store and whether
    /// it holds a Brindle secret.
    RecheckAsked,
    /// A start's read without a prompt found this.
    Read(ReadFound),
    WorkstationLocked,
}

/// The window warning secrets put up: there is no store, for a reason that
/// can't pass, so programs start without their secrets. While a start can
/// wait instead, its zone's cover says why, and nothing warns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowWarning(Unavailable);

impl WindowWarning {
    /// The warning for a store that isn't there because of `why`; none
    /// while the reason can pass.
    pub fn lasting(why: Unavailable) -> Option<Self> {
        (!why.passes()).then_some(Self(why))
    }

    /// Why there is no store.
    pub fn reason(&self) -> &Unavailable {
        &self.0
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
    /// Put up the window's warning, which stays: its reason can't pass.
    Warn(WindowWarning),
    /// The unlock failed, with this cause: a waiting zone's cover says it,
    /// and with none waiting the shell says it once
    /// ([`super::notices::unlock_failure`]).
    UnlockFailed(String),
}

impl LockState {
    /// The state a run starts in, before its first check.
    pub const START: Self = Self::locked(Held::Unknown);

    /// Locked, with no failed unlock to tell of.
    pub const fn locked(held: Held) -> Self {
        Self::Locked { held, failed: None }
    }

    /// What the lock knows of whether the store holds a Brindle secret;
    /// not known in the states that don't keep it.
    pub fn held(&self) -> Held {
        match self {
            Self::Locked { held, .. } | Self::Unlocking { held } | Self::Unlocked { held } => *held,
            Self::Unavailable(_) | Self::Finding(_) | Self::CheckingFirst => Held::Unknown,
        }
    }

    /// Whether the command palette offers Unlock Secrets: while locked with
    /// a Brindle secret known to be in the store and no prompt showing, or
    /// while the store isn't there for a reason that can pass (it checks
    /// again).
    pub fn offers_unlock(&self) -> bool {
        match self {
            Self::Locked { held, .. } => *held == Held::Secrets,
            Self::Unavailable(why) => why.passes(),
            Self::Unlocking { .. } | Self::Unlocked { .. } | Self::Finding(_) | Self::CheckingFirst => false,
        }
    }
}

/// What a missing store asks of the window: the warning, if the reason
/// can't pass.
fn warn_missing(why: Unavailable) -> Vec<Effect> {
    WindowWarning::lasting(why).map(Effect::Warn).into_iter().collect()
}

/// What a failed unlock leaves to tell: its cause. A dismissed one was the
/// person's own choice.
fn cause(failure: UnlockFailure) -> Option<String> {
    match failure {
        UnlockFailure::Dismissed => None,
        UnlockFailure::Failed(cause) => Some(cause),
    }
}

/// The state after `event`, and what the shell does about it.
pub fn step(state: LockState, event: LockEvent) -> (LockState, Vec<Effect>) {
    use Effect::{CancelPrompt, Check, Prompt};
    use LockState::{CheckingFirst, Finding, Locked, Unavailable as Missing, Unlocked, Unlocking};
    let locked = LockState::locked;
    match (state, event) {
        // The person's Unlock prompts only with a secret known to be held.
        (Locked { held: Held::Secrets, .. }, LockEvent::UnlockAsked) => (Unlocking { held: Held::Secrets }, vec![Prompt]),
        // Nothing to unlock for.
        (state @ Locked { held: Held::Empty, .. }, LockEvent::UnlockAsked) => (state, Vec::new()),
        // Not known yet: check, with no prompt; Unlock is offered once a
        // secret is found.
        (state @ Locked { held: Held::Unknown, .. }, LockEvent::UnlockAsked) => (state, vec![Check]),
        // The first secret's Save prompts only into a store known to hold
        // none; while that isn't known, a check decides.
        (Locked { held: Held::Empty, .. }, LockEvent::FirstSecretAsked) => (Unlocking { held: Held::Empty }, vec![Prompt]),
        (Locked { held: Held::Unknown, .. }, LockEvent::FirstSecretAsked) => (CheckingFirst, vec![Check]),
        // It holds one: the section's Unlock is the way, not a write.
        (state @ Locked { held: Held::Secrets, .. }, LockEvent::FirstSecretAsked) => (state, Vec::new()),
        // No prompt shows: an answer for one is stale (a prompt cancelled
        // by a workstation lock answers late).
        (state @ Locked { .. }, LockEvent::UnlockSucceeded | LockEvent::UnlockFailed(_) | LockEvent::WorkstationLocked) => {
            (state, Vec::new())
        }
        // Found at a check, before any start went without: no warning yet.
        (Locked { .. }, LockEvent::NoStore(why)) => (Missing(why), Vec::new()),
        // A check that couldn't tell keeps what was known.
        (Locked { held, failed }, LockEvent::HoldsSecrets(found)) => {
            (Locked { held: held.learned(found), failed }, Vec::new())
        }
        (state @ Locked { .. }, LockEvent::RecheckAsked) => (state, vec![Check]),
        (Locked { held, .. }, LockEvent::Read(ReadFound::Open)) => (Unlocked { held }, Vec::new()),
        (Locked { failed, .. }, LockEvent::Read(ReadFound::Locked { held })) => (Locked { held, failed }, Vec::new()),
        (Locked { .. }, LockEvent::Read(ReadFound::NoStore(why))) => (Missing(why.clone()), warn_missing(why)),

        // One prompt, however many ask.
        (
            state @ Unlocking { .. },
            LockEvent::UnlockAsked | LockEvent::FirstSecretAsked | LockEvent::RecheckAsked | LockEvent::Read(_),
        ) => (state, Vec::new()),
        (Unlocking { held }, LockEvent::UnlockSucceeded) => (Unlocked { held }, Vec::new()),
        (Unlocking { held }, LockEvent::UnlockFailed(failure)) => {
            let failed = cause(failure);
            let effects = failed.clone().map(Effect::UnlockFailed).into_iter().collect();
            (Locked { held, failed }, effects)
        }
        // The store went while the prompt showed (a check found it gone,
        // or the prompt's own answer did): the prompt is cancelled, so none
        // is left showing that a later workstation lock couldn't reach.
        (Unlocking { .. }, LockEvent::NoStore(why)) => {
            let mut effects = vec![CancelPrompt];
            effects.extend(warn_missing(why.clone()));
            (Missing(why), effects)
        }
        (Unlocking { held }, LockEvent::HoldsSecrets(found)) => (Unlocking { held: held.learned(found) }, Vec::new()),
        // No prompt survives a workstation lock: it is cancelled, and ends
        // as a dismissed one would.
        (Unlocking { held }, LockEvent::WorkstationLocked) => (locked(held), vec![CancelPrompt]),

        (
            state @ Unlocked { .. },
            LockEvent::UnlockAsked | LockEvent::FirstSecretAsked | LockEvent::UnlockSucceeded | LockEvent::UnlockFailed(_),
        ) => (state, Vec::new()),
        (Unlocked { .. }, LockEvent::NoStore(why)) => (Missing(why.clone()), warn_missing(why)),
        (Unlocked { held }, LockEvent::HoldsSecrets(found)) => (Unlocked { held: held.learned(found) }, Vec::new()),
        (state @ Unlocked { .. }, LockEvent::RecheckAsked) => (state, vec![Check]),
        (state @ Unlocked { .. }, LockEvent::Read(ReadFound::Open)) => (state, Vec::new()),
        // The provider locked the store itself, or Windows forgot its key.
        (Unlocked { .. }, LockEvent::Read(ReadFound::Locked { held })) => (locked(held), Vec::new()),
        (Unlocked { .. }, LockEvent::Read(ReadFound::NoStore(why))) => (Missing(why.clone()), warn_missing(why)),
        // The next start reads without a prompt, and goes without while
        // the store is locked.
        (Unlocked { held }, LockEvent::WorkstationLocked) => (locked(held), Vec::new()),

        // Checked first, without a prompt: the prompt comes only once a
        // store holding a Brindle secret is found.
        (Missing(why), LockEvent::UnlockAsked) if why.passes() => (Finding(why), vec![Check]),
        (Missing(why), LockEvent::RecheckAsked) if why.passes() => (Missing(why), vec![Check]),
        (
            state @ Missing(_),
            LockEvent::UnlockAsked
            | LockEvent::FirstSecretAsked
            | LockEvent::RecheckAsked
            | LockEvent::UnlockSucceeded
            | LockEvent::UnlockFailed(_)
            | LockEvent::WorkstationLocked,
        ) => (state, Vec::new()),
        (Missing(_), LockEvent::NoStore(why)) => (Missing(why), Vec::new()),
        (Missing(_), LockEvent::HoldsSecrets(held)) => (locked(held), Vec::new()),
        // It answered, so it is there after all; whether it holds a secret
        // is checked when next needed.
        (Missing(_), LockEvent::Read(ReadFound::Open)) => (Unlocked { held: Held::Unknown }, Vec::new()),
        (Missing(_), LockEvent::Read(ReadFound::Locked { held })) => (locked(held), Vec::new()),
        (Missing(_), LockEvent::Read(ReadFound::NoStore(why))) => (Missing(why.clone()), warn_missing(why)),

        // The check under way answers.
        (
            state @ Finding(_),
            LockEvent::UnlockAsked
            | LockEvent::FirstSecretAsked
            | LockEvent::RecheckAsked
            | LockEvent::UnlockSucceeded
            | LockEvent::UnlockFailed(_),
        ) => (state, Vec::new()),
        (Finding(_), LockEvent::HoldsSecrets(Held::Secrets)) => (Unlocking { held: Held::Secrets }, vec![Prompt]),
        // None, or not known (review S5): nothing to prompt for.
        (Finding(_), LockEvent::HoldsSecrets(held @ (Held::Empty | Held::Unknown))) => (locked(held), Vec::new()),
        (Finding(_), LockEvent::NoStore(why) | LockEvent::Read(ReadFound::NoStore(why))) => {
            (Missing(why.clone()), warn_missing(why))
        }
        // Open already: nothing to prompt for.
        (Finding(_), LockEvent::Read(ReadFound::Open)) => (Unlocked { held: Held::Unknown }, Vec::new()),
        // A start's read found it first: the check's answer is still to
        // come, and decides whether to prompt.
        (state @ Finding(_), LockEvent::Read(ReadFound::Locked { .. })) => (state, Vec::new()),
        // The ask ends with the lock; the check's answer then only finds
        // the store.
        (Finding(why), LockEvent::WorkstationLocked) => (Missing(why), Vec::new()),

        // The check the first secret's Save started answers: the prompt
        // shows only for a store that holds none.
        (
            state @ CheckingFirst,
            LockEvent::UnlockAsked
            | LockEvent::FirstSecretAsked
            | LockEvent::RecheckAsked
            | LockEvent::UnlockSucceeded
            | LockEvent::UnlockFailed(_)
            | LockEvent::Read(ReadFound::Locked { held: Held::Empty | Held::Unknown }),
        ) => (state, Vec::new()),
        // None, or not known: a locked store that can't be searched, with
        // no saved flag and no secret mapped (review S5). The Save is the
        // person's own, and it is the only way such a store gets its first
        // secret.
        (CheckingFirst, LockEvent::HoldsSecrets(held @ (Held::Empty | Held::Unknown))) => (Unlocking { held }, vec![Prompt]),
        // It holds one: the Save is refused, and the section offers Unlock.
        (CheckingFirst, LockEvent::HoldsSecrets(Held::Secrets)) => (locked(Held::Secrets), Vec::new()),
        // It holds one, as a start's read found.
        (CheckingFirst, LockEvent::Read(ReadFound::Locked { held: Held::Secrets })) => (locked(Held::Secrets), Vec::new()),
        // Open already: the Save writes, with no prompt.
        (CheckingFirst, LockEvent::Read(ReadFound::Open)) => (Unlocked { held: Held::Unknown }, Vec::new()),
        (CheckingFirst, LockEvent::NoStore(why)) => (Missing(why), Vec::new()),
        (CheckingFirst, LockEvent::Read(ReadFound::NoStore(why))) => (Missing(why.clone()), warn_missing(why)),
        // The ask ends with the lock.
        (CheckingFirst, LockEvent::WorkstationLocked) => (locked(Held::Unknown), Vec::new()),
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
    /// What the look saw of whether it holds a Brindle secret.
    pub seen: Seen,
}

/// What a check without a prompt is to the lock: whether the store is
/// there (`available`) and, when it is, whether it is open and holds a
/// Brindle secret (`look`, read with [`held_of`] and `config_maps`,
/// whether the config maps any secret). An open store is told first, so a
/// check an Unlock started finds nothing to prompt for.
pub fn check_events(
    available: Result<(), Unavailable>,
    config_maps: bool,
    look: impl FnOnce() -> Result<Found, StoreError>,
) -> Vec<LockEvent> {
    match available.map(|()| look()) {
        Err(why) => vec![LockEvent::NoStore(why)],
        Ok(Ok(Found { open, seen })) => {
            let open = open.then_some(LockEvent::Read(ReadFound::Open));
            open.into_iter().chain([LockEvent::HoldsSecrets(held_of(seen, config_maps))]).collect()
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
        LockState::Locked { .. } | LockState::Unlocking { .. } | LockState::Unlocked { .. } | LockState::CheckingFirst => {
            ReadPlan::Read
        }
        LockState::Unavailable(why) | LockState::Finding(why) if why.passes() => ReadPlan::CheckFirst,
        LockState::Unavailable(why) | LockState::Finding(why) => ReadPlan::Without(why.clone()),
    }
}

/// What a start's read gathered off the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    /// A check first found no store.
    NoStore(Unavailable),
    /// Each secret's lookup without a prompt; `holds`, what a look saw of
    /// whether the store holds any Brindle secret, asked when a check came
    /// first or a lookup found the store locked (`None` otherwise).
    Looked { looked_up: BTreeMap<SecretName, Lookup>, holds: Option<Result<Seen, StoreError>>, checked: bool },
}

/// What a start gets from its `read`, and what the read tells the lock. A
/// read that found the store locked while it holds no Brindle secret is a
/// missing secret: no Unlock would give it. A start wants a secret only
/// because the config maps one, so a locked store with no saved flag
/// counts as holding one ([`held_of`]).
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
        Some(Ok(seen)) => Some(held_of(seen, !wanted.is_empty())),
        None => None,
    };
    let mut events: Vec<LockEvent> = holds.filter(|_| checked).map(LockEvent::HoldsSecrets).into_iter().collect();
    let no_store = looked_up.values().find_map(|lookup| match lookup {
        Lookup::NoStore(why) => Some(why.clone()),
        Lookup::Found(_) | Lookup::Missing | Lookup::Locked | Lookup::Unreadable(_) => None,
    });
    let open = looked_up.values().any(|lookup| matches!(lookup, Lookup::Found(_) | Lookup::Missing));
    // A lookup found it locked; whether it holds a secret is what the read
    // asked, or unknown when it didn't.
    let held = holds.unwrap_or(Held::Unknown);
    let found = if let Some(why) = no_store {
        Some(ReadFound::NoStore(why))
    } else if plan::found_locked(&looked_up) {
        Some(ReadFound::Locked { held })
    } else {
        open.then_some(ReadFound::Open)
    };
    events.extend(found.map(LockEvent::Read));
    let looked_up = match held {
        Held::Empty => plan::locked_as_missing(looked_up),
        Held::Secrets | Held::Unknown => looked_up,
    };
    (plan::resolve(wanted, &looked_up), events)
}

/// What a write's `outcome` tells the lock: a store found locked although
/// the lock said open (its provider locked it) locks it again, not knowing
/// yet whether it holds a Brindle secret; either way a check without a
/// prompt follows, which tells.
pub fn after_write<T>(outcome: &Result<T, StoreError>) -> Vec<LockEvent> {
    let found_locked = matches!(outcome, Err(StoreError::Locked));
    let relock = found_locked.then_some(LockEvent::Read(ReadFound::Locked { held: Held::Unknown }));
    relock.into_iter().chain([LockEvent::RecheckAsked]).collect()
}

/// What a call waiting for the unlock (the settings' Save of a first
/// secret) is answered once the lock is `state` after `event`: open
/// (`Ok`), or why not; `None` while no prompt, or the check before it, has
/// answered yet.
pub fn waiter_answer(state: &LockState, event: &LockEvent) -> Option<Result<(), StoreError>> {
    match state {
        LockState::Unlocked { .. } => Some(Ok(())),
        LockState::Unlocking { .. } | LockState::Finding(_) | LockState::CheckingFirst => None,
        LockState::Unavailable(why) => Some(Err(StoreError::Unavailable(why.clone()))),
        LockState::Locked { .. } => Some(Err(match event {
            LockEvent::UnlockFailed(UnlockFailure::Dismissed) | LockEvent::WorkstationLocked => StoreError::Dismissed,
            LockEvent::UnlockFailed(UnlockFailure::Failed(why)) => StoreError::Failed(why.clone()),
            LockEvent::UnlockAsked
            | LockEvent::FirstSecretAsked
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
    /// The store is locked and holds no Brindle secret, or isn't known to
    /// hold one yet: the Save asks for the first secret's unlock
    /// ([`LockEvent::FirstSecretAsked`], which checks first while that
    /// isn't known), then writes.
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
        LockState::Locked { held: Held::Empty | Held::Unknown, .. } | LockState::CheckingFirst => WriteRoute::UnlockFirst,
        LockState::Locked { held: Held::Secrets, .. } | LockState::Unlocking { .. } => WriteRoute::Refuse(StoreError::Locked),
        LockState::Unavailable(why) | LockState::Finding(why) => WriteRoute::Refuse(StoreError::Unavailable(why.clone())),
    }
}

/// Whether a request from another process (`brindle secret set` or `rm`,
/// handed to this instance) is carried out in `state`: only while
/// unlocked, never with a prompt; else why not.
pub fn carries_out(state: &LockState) -> Result<(), StoreError> {
    match state {
        LockState::Unlocked { .. } => Ok(()),
        LockState::Locked { .. } | LockState::Unlocking { .. } | LockState::CheckingFirst => Err(StoreError::Locked),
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

    const HELD: LockState = LockState::locked(Held::Secrets);
    const EMPTY: LockState = LockState::locked(Held::Empty);
    const UNKNOWN: LockState = LockState::locked(Held::Unknown);
    const EVERY_HELD: [Held; 3] = [Held::Unknown, Held::Empty, Held::Secrets];
    const LISTED_SECRETS: Seen = Seen::Listed { holds_secrets: true };

    fn every_state() -> Vec<LockState> {
        let mut states = Vec::new();
        for held in EVERY_HELD {
            states.extend([LockState::locked(held), LockState::Unlocking { held }, LockState::Unlocked { held }]);
        }
        for why in [Unavailable::NoSecretService, Unavailable::NoWindowsHello, Unavailable::StoreFailed("x".into()), Unavailable::Unsupported] {
            states.extend([LockState::Unavailable(why.clone()), LockState::Finding(why)]);
        }
        states.push(LockState::CheckingFirst);
        states
    }

    /// The states only the person's ask enters.
    fn entered_by_an_ask(state: &LockState) -> bool {
        matches!(state, LockState::Unlocking { .. } | LockState::Finding(_) | LockState::CheckingFirst)
    }

    /// Every event but the person's asks.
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
        events.extend(EVERY_HELD.map(LockEvent::HoldsSecrets));
        events.extend(EVERY_HELD.map(|held| LockEvent::Read(ReadFound::Locked { held })));
        events
    }

    fn every_event() -> Vec<LockEvent> {
        let mut events = unasked_events();
        events.extend([LockEvent::UnlockAsked, LockEvent::FirstSecretAsked]);
        events
    }

    /// The user's rule: no event sequence without the person's ask yields a
    /// prompt, from any state that sequence can start in without one. Every
    /// sequence of up to four unasked events is tried from every state an
    /// unasked run can reach (all but those only an ask enters).
    #[test]
    fn no_event_sequence_without_an_asked_unlock_prompts() {
        let starts: Vec<LockState> = every_state().into_iter().filter(|state| !entered_by_an_ask(state)).collect();
        let events = unasked_events();
        let mut frontier: Vec<LockState> = starts;
        for _ in 0..4 {
            let mut next = Vec::new();
            for state in &frontier {
                for event in &events {
                    let (after, effects) = step(state.clone(), event.clone());
                    assert!(!effects.contains(&Effect::Prompt), "{state:?} + {event:?} prompted");
                    assert!(!entered_by_an_ask(&after), "{state:?} + {event:?} reached {after:?} without an ask");
                    if !next.contains(&after) {
                        next.push(after);
                    }
                }
            }
            frontier = next;
        }
    }

    /// Both halves of the rule, in the model rather than the views: a
    /// prompt needs a Brindle secret known to be held (the person's
    /// Unlock, or the check it started finding one), or the first secret's
    /// Save into a store known to hold none (at once, or once the check it
    /// started finds none). An ask made while that isn't known prompts
    /// nothing; it checks.
    #[test]
    fn a_prompt_needs_a_held_secret_or_a_first_secret_into_an_empty_store() {
        for state in every_state() {
            for event in every_event() {
                let prompted = step(state.clone(), event.clone()).1.contains(&Effect::Prompt);
                let allowed = matches!(
                    (&state, &event),
                    (LockState::Locked { held: Held::Secrets, .. }, LockEvent::UnlockAsked)
                        | (LockState::Finding(_), LockEvent::HoldsSecrets(Held::Secrets))
                        | (LockState::Locked { held: Held::Empty, .. }, LockEvent::FirstSecretAsked)
                        | (LockState::CheckingFirst, LockEvent::HoldsSecrets(Held::Empty | Held::Unknown))
                );
                assert_eq!(prompted, allowed, "{state:?} + {event:?}");
            }
        }
        assert_eq!(step(UNKNOWN, LockEvent::UnlockAsked), (UNKNOWN, vec![Effect::Check]));
        assert_eq!(step(UNKNOWN, LockEvent::FirstSecretAsked), (LockState::CheckingFirst, vec![Effect::Check]));
        assert_eq!(step(EMPTY, LockEvent::UnlockAsked), (EMPTY, Vec::new()));
        assert_eq!(step(HELD, LockEvent::FirstSecretAsked), (HELD, Vec::new()));
    }

    /// Every way out of `Unlocking` but the prompt's own success or failure
    /// cancels the prompt, so none is left showing that a later workstation
    /// lock can't reach (S2 of the change's review).
    #[test]
    fn leaving_unlocking_but_by_the_prompts_answer_cancels_the_prompt() {
        for held in EVERY_HELD {
            for event in every_event() {
                let (after, effects) = step(LockState::Unlocking { held }, event.clone());
                let answered = matches!(event, LockEvent::UnlockSucceeded | LockEvent::UnlockFailed(_));
                if !matches!(after, LockState::Unlocking { .. }) && !answered {
                    assert!(effects.contains(&Effect::CancelPrompt), "Unlocking {{ {held:?} }} + {event:?}: {effects:?}");
                }
            }
        }
        // A check finding no store while the prompt shows.
        let (state, effects) = step(LockState::Unlocking { held: Held::Secrets }, LockEvent::NoStore(Unavailable::NoSecretService));
        assert_eq!(state, LockState::Unavailable(Unavailable::NoSecretService));
        assert_eq!(effects[0], Effect::CancelPrompt);
    }

    /// With no Brindle secret in the store, Unlock isn't offered, and a
    /// store found locked warns of nothing.
    #[test]
    fn with_no_secrets_there_is_no_warning_and_no_unlock_offer() {
        assert!(!EMPTY.offers_unlock());
        assert!(!UNKNOWN.offers_unlock(), "not before it is known");
        let (state, effects) = step(EMPTY, LockEvent::Read(ReadFound::Locked { held: Held::Empty }));
        assert_eq!((state.clone(), effects), (EMPTY, Vec::new()));
        assert!(!state.offers_unlock());
        // Every secret deleted: nothing left to unlock.
        assert_eq!(step(HELD, LockEvent::HoldsSecrets(Held::Empty)), (EMPTY, Vec::new()));
    }

    /// With secrets held, a start's locked read offers Unlock with no
    /// window warning (the start's zone says it), and the ask prompts once.
    #[test]
    fn a_locked_read_with_secrets_offers_unlock_which_prompts_once() {
        let (state, effects) = step(LockState::START, LockEvent::Read(ReadFound::Locked { held: Held::Secrets }));
        assert_eq!((state.clone(), effects), (HELD, Vec::new()));
        assert!(state.offers_unlock());
        let (state, effects) = run(state, vec![LockEvent::UnlockAsked, LockEvent::UnlockAsked]);
        assert_eq!((state.clone(), effects), (LockState::Unlocking { held: Held::Secrets }, vec![Effect::Prompt]));
        assert!(!state.offers_unlock(), "not while the prompt shows");
        assert_eq!(step(state, LockEvent::UnlockSucceeded), (LockState::Unlocked { held: Held::Secrets }, Vec::new()));
    }

    /// A failed unlock's cause is kept while the lock stays locked, for the
    /// waiting cover; the next unlock drops it, and a dismissed one leaves
    /// none.
    #[test]
    fn a_failed_unlock_keeps_its_cause_until_the_next_one() {
        let failed = LockState::Locked { held: Held::Secrets, failed: Some("bus".into()) };
        let events = vec![LockEvent::UnlockAsked, LockEvent::UnlockFailed(UnlockFailure::Failed("bus".into()))];
        assert_eq!(run(HELD, events).0, failed);
        let asked = LockState::Unlocking { held: Held::Secrets };
        let failure = LockEvent::UnlockFailed(UnlockFailure::Failed("bus".into()));
        assert_eq!(step(asked, failure.clone()).1, [Effect::UnlockFailed("bus".into())]);
        // A cancelled prompt's late answer tells nothing.
        assert_eq!(step(HELD, failure), (HELD, Vec::new()));
        for event in [
            LockEvent::RecheckAsked,
            LockEvent::HoldsSecrets(Held::Secrets),
            LockEvent::Read(ReadFound::Locked { held: Held::Secrets }),
            LockEvent::UnlockFailed(UnlockFailure::Dismissed),
            LockEvent::WorkstationLocked,
        ] {
            assert_eq!(step(failed.clone(), event.clone()).0, failed, "{event:?}");
        }
        let events = vec![LockEvent::UnlockAsked, LockEvent::UnlockFailed(UnlockFailure::Dismissed)];
        assert_eq!(run(failed.clone(), events).0, HELD, "dismissed: nothing to tell");
        let events = vec![LockEvent::UnlockAsked, LockEvent::WorkstationLocked];
        assert_eq!(run(failed.clone(), events).0, HELD);
        assert_eq!(run(failed, vec![LockEvent::Read(ReadFound::Open), LockEvent::WorkstationLocked]).0, HELD);
    }

    /// The first secret's Save before the check answered: it checks, and
    /// prompts only if the store holds none (S3 of the change's review).
    #[test]
    fn a_first_secrets_save_before_the_check_answered_checks_first() {
        let (checking, effects) = step(LockState::START, LockEvent::FirstSecretAsked);
        assert_eq!((checking.clone(), effects), (LockState::CheckingFirst, vec![Effect::Check]));
        assert!(!checking.offers_unlock());
        assert_eq!(waiter_answer(&checking, &LockEvent::FirstSecretAsked), None);
        assert_eq!(write_route(&checking), WriteRoute::UnlockFirst, "a second Save waits for the same check");
        assert_eq!(step(checking.clone(), LockEvent::FirstSecretAsked), (LockState::CheckingFirst, Vec::new()));
        // It holds none: the prompt.
        assert_eq!(
            step(checking.clone(), LockEvent::HoldsSecrets(Held::Empty)),
            (LockState::Unlocking { held: Held::Empty }, vec![Effect::Prompt])
        );
        // It holds one: refused, with no prompt, and the section offers
        // Unlock.
        let (state, effects) = step(checking.clone(), LockEvent::HoldsSecrets(Held::Secrets));
        assert_eq!((state.clone(), effects), (HELD, Vec::new()));
        assert_eq!(waiter_answer(&state, &LockEvent::HoldsSecrets(Held::Secrets)), Some(Err(StoreError::Locked)));
        // Open already: the Save writes.
        let open = check_events(Ok(()), false, || Ok(Found { open: true, seen: LISTED_SECRETS }));
        let (state, effects) = run(checking.clone(), open);
        assert_eq!(state, LockState::Unlocked { held: Held::Secrets });
        assert!(!effects.contains(&Effect::Prompt));
        // A workstation lock ends the ask.
        let (state, effects) = step(checking, LockEvent::WorkstationLocked);
        assert_eq!((state.clone(), effects), (UNKNOWN, Vec::new()));
        assert_eq!(waiter_answer(&state, &LockEvent::WorkstationLocked), Some(Err(StoreError::Dismissed)));
    }

    #[test]
    fn a_dismissed_unlock_says_nothing_and_stays_locked() {
        let (state, effects) = run(HELD, vec![LockEvent::UnlockAsked, LockEvent::UnlockFailed(UnlockFailure::Dismissed)]);
        assert_eq!(state, HELD);
        assert_eq!(effects, [Effect::Prompt]);
        assert!(state.offers_unlock());
        // Later reads go without, with no prompt.
        assert_eq!(read_plan(&state), ReadPlan::Read);
        let (_, effects) = step(state, LockEvent::Read(ReadFound::Locked { held: Held::Secrets }));
        assert!(!effects.contains(&Effect::Prompt));
    }

    /// A workstation lock while the prompt shows cancels it, and ends
    /// Locked as if it was dismissed; its late answer changes nothing.
    #[test]
    fn a_workstation_lock_during_unlocking_cancels_the_prompt_and_ends_locked() {
        let (state, effects) = step(LockState::Unlocking { held: Held::Secrets }, LockEvent::WorkstationLocked);
        assert_eq!(state, HELD);
        assert_eq!(effects, [Effect::CancelPrompt]);
        for late in [LockEvent::UnlockSucceeded, LockEvent::UnlockFailed(UnlockFailure::Dismissed)] {
            assert_eq!(step(HELD, late), (HELD, Vec::new()));
        }
        // A first secret's prompt: cancelled too.
        let (state, effects) = step(LockState::Unlocking { held: Held::Empty }, LockEvent::WorkstationLocked);
        assert_eq!((state, effects), (EMPTY, vec![Effect::CancelPrompt]));
        // Unlocked: locked again, quietly.
        assert_eq!(step(LockState::Unlocked { held: Held::Secrets }, LockEvent::WorkstationLocked), (HELD, Vec::new()));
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
        assert_eq!((state.clone(), effects), (LockState::Unlocked { held: Held::Secrets }, Vec::new()));
        let (state, effects) = step(state, LockEvent::Read(ReadFound::Locked { held: Held::Secrets }));
        assert_eq!((state, effects), (HELD, Vec::new()));
        // While the prompt shows, a read changes nothing.
        let unlocking = LockState::Unlocking { held: Held::Secrets };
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
                step(finding.clone(), LockEvent::HoldsSecrets(Held::Secrets)),
                (LockState::Unlocking { held: Held::Secrets }, vec![Effect::Prompt])
            );
            assert_eq!(step(finding.clone(), LockEvent::HoldsSecrets(Held::Empty)), (EMPTY, Vec::new()));
            let (state, effects) = step(finding, LockEvent::NoStore(why.clone()));
            assert_eq!((state, effects), (missing.clone(), Vec::new()));
            assert_eq!(step(missing.clone(), LockEvent::RecheckAsked), (missing.clone(), vec![Effect::Check]));
            assert_eq!(step(missing, LockEvent::HoldsSecrets(Held::Secrets)), (HELD, Vec::new()));
        }
    }

    #[test]
    fn a_platform_with_no_store_never_checks_or_offers_unlock() {
        let unsupported = LockState::Unavailable(Unavailable::Unsupported);
        assert!(!unsupported.offers_unlock());
        assert_eq!(read_plan(&unsupported), ReadPlan::Without(Unavailable::Unsupported));
        assert_eq!(step(unsupported.clone(), LockEvent::UnlockAsked), (unsupported.clone(), Vec::new()));
        assert_eq!(step(unsupported.clone(), LockEvent::RecheckAsked), (unsupported.clone(), Vec::new()));
        let (state, effects) = step(unsupported, LockEvent::Read(ReadFound::NoStore(Unavailable::Unsupported)));
        assert_eq!(effects, [Effect::Warn(WindowWarning(Unavailable::Unsupported))]);
        assert_eq!(state, LockState::Unavailable(Unavailable::Unsupported));
    }

    /// Only a reason that can't pass warns, and only once a start goes
    /// without.
    #[test]
    fn only_a_lasting_reason_warns_once_a_start_goes_without() {
        assert_eq!(step(LockState::START, LockEvent::NoStore(Unavailable::Unsupported)).1, Vec::new());
        for why in [Unavailable::NoSecretService, Unavailable::NoWindowsHello, Unavailable::StoreFailed("x".into())] {
            assert_eq!(WindowWarning::lasting(why.clone()), None);
            assert_eq!(step(HELD, LockEvent::Read(ReadFound::NoStore(why))).1, Vec::new());
        }
        let warning = WindowWarning::lasting(Unavailable::Unsupported).expect("it can't pass");
        assert_eq!(warning.reason(), &Unavailable::Unsupported);
        assert_eq!(step(HELD, LockEvent::Read(ReadFound::NoStore(Unavailable::Unsupported))).1, [Effect::Warn(warning)]);
    }

    #[test]
    fn the_section_and_writes_ask_for_a_check() {
        for state in [HELD, UNKNOWN, LockState::Unlocked { held: Held::Empty }] {
            assert_eq!(step(state.clone(), LockEvent::RecheckAsked), (state, vec![Effect::Check]));
        }
        let unlocking = LockState::Unlocking { held: Held::Empty };
        assert_eq!(step(unlocking.clone(), LockEvent::HoldsSecrets(Held::Secrets)), (LockState::Unlocking { held: Held::Secrets }, Vec::new()));
        assert_eq!(step(unlocking.clone(), LockEvent::RecheckAsked), (unlocking, Vec::new()));
    }

    /// N6 of the change's review: a write that found the store locked
    /// relocks it, not knowing yet whether it holds a secret (no Unlock
    /// offered, and the warning as it was); the check that follows tells.
    #[test]
    fn a_write_that_found_the_store_locked_relocks_and_checks() {
        assert_eq!(after_write(&Ok(())), [LockEvent::RecheckAsked]);
        assert_eq!(after_write::<()>(&Err(StoreError::Failed("x".into()))), [LockEvent::RecheckAsked]);
        let found_locked = after_write::<()>(&Err(StoreError::Locked));
        assert_eq!(found_locked, [LockEvent::Read(ReadFound::Locked { held: Held::Unknown }), LockEvent::RecheckAsked]);
        let (state, effects) = run(LockState::Unlocked { held: Held::Secrets }, found_locked);
        assert_eq!((state.clone(), effects), (UNKNOWN, vec![Effect::Check]));
        assert!(!state.offers_unlock(), "not before the check answers");
        let (state, effects) = step(state, LockEvent::HoldsSecrets(Held::Secrets));
        assert_eq!((state.clone(), effects), (HELD, Vec::new()));
        assert!(state.offers_unlock());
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
        let found = |open, holds_secrets| move || Ok(Found { open, seen: Seen::Listed { holds_secrets } });
        assert_eq!(check_events(Ok(()), false, found(false, true)), [LockEvent::HoldsSecrets(Held::Secrets)]);
        assert_eq!(
            check_events(Ok(()), true, found(true, false)),
            [LockEvent::Read(ReadFound::Open), LockEvent::HoldsSecrets(Held::Empty)],
            "a listing wins over the config"
        );
        assert_eq!(
            check_events(Err(Unavailable::NoSecretService), false, || unreachable!("no store: not asked")),
            [LockEvent::NoStore(Unavailable::NoSecretService)]
        );
        assert_eq!(
            check_events(Ok(()), false, || Err(StoreError::Unavailable(Unavailable::NoSecretService))),
            [LockEvent::NoStore(Unavailable::NoSecretService)]
        );
        assert!(matches!(
            check_events(Ok(()), false, || Err(StoreError::Failed("bus".into())))[..],
            [LockEvent::NoStore(Unavailable::StoreFailed(_))]
        ));
        // A locked store that wasn't listed: the flag, else the config.
        let locked = |flag| move || Ok(Found { open: false, seen: Seen::Locked { flag } });
        assert_eq!(check_events(Ok(()), true, locked(Some(false))), [LockEvent::HoldsSecrets(Held::Empty)]);
        assert_eq!(check_events(Ok(()), true, locked(None)), [LockEvent::HoldsSecrets(Held::Secrets)]);
        assert_eq!(check_events(Ok(()), false, locked(None)), [LockEvent::HoldsSecrets(Held::Unknown)]);
    }

    /// Review S5: whether the store holds a Brindle secret, without ever
    /// searching a locked store. A listing says; a locked store that wasn't
    /// listed has the flag the last listing saved; with none, a secret
    /// mapped in the config counts as held; with neither, it isn't known.
    #[test]
    fn held_comes_from_the_listing_else_the_flag_else_the_config_else_is_unknown() {
        for config_maps in [false, true] {
            assert_eq!(held_of(Seen::Listed { holds_secrets: true }, config_maps), Held::Secrets);
            assert_eq!(held_of(Seen::Listed { holds_secrets: false }, config_maps), Held::Empty, "the listing wins");
            assert_eq!(held_of(Seen::Locked { flag: Some(true) }, config_maps), Held::Secrets);
            assert_eq!(held_of(Seen::Locked { flag: Some(false) }, config_maps), Held::Empty, "the flag wins");
        }
        assert_eq!(held_of(Seen::Locked { flag: None }, true), Held::Secrets, "the config's fallback");
        assert_eq!(held_of(Seen::Locked { flag: None }, false), Held::Unknown);
    }

    /// Not known: Unlock isn't offered, and no ask prompts
    /// but the first secret's Save; a check that can't tell keeps what was
    /// known before.
    #[test]
    fn a_check_that_cant_tell_offers_no_unlock_and_keeps_what_was_known() {
        let unknown = LockEvent::HoldsSecrets(Held::Unknown);
        assert_eq!(step(LockState::START, unknown.clone()), (UNKNOWN, Vec::new()));
        assert!(!UNKNOWN.offers_unlock());
        assert_eq!(step(HELD, unknown.clone()), (HELD, Vec::new()), "kept");
        assert_eq!(step(EMPTY, unknown.clone()), (EMPTY, Vec::new()), "kept");
        let missing = LockState::Unavailable(Unavailable::NoSecretService);
        assert_eq!(step(missing.clone(), unknown.clone()), (UNKNOWN, Vec::new()));
        // The person's Unlock while the store was missing finds it, but
        // can't tell whether it holds a secret: no prompt.
        let (finding, _) = step(missing, LockEvent::UnlockAsked);
        assert_eq!(step(finding, unknown.clone()), (UNKNOWN, Vec::new()));
        let (state, effects) = run(UNKNOWN, vec![LockEvent::UnlockAsked, unknown.clone()]);
        assert_eq!((state, effects), (UNKNOWN, vec![Effect::Check]));
        // The first secret's Save is the person's own: it prompts.
        let (state, effects) = run(UNKNOWN, vec![LockEvent::FirstSecretAsked, unknown]);
        assert_eq!((state, effects), (LockState::Unlocking { held: Held::Unknown }, vec![Effect::Check, Effect::Prompt]));
    }

    /// A check finding the store open moves the lock to unlocked, with no
    /// prompt: one an Unlock started (with the store missing before) too.
    #[test]
    fn a_check_that_finds_the_store_open_unlocks_without_a_prompt() {
        let open = check_events(Ok(()), false, || Ok(Found { open: true, seen: LISTED_SECRETS }));
        for start in [HELD, LockState::Finding(Unavailable::NoSecretService), LockState::Unavailable(Unavailable::NoSecretService)] {
            let (state, effects) = run(start.clone(), open.clone());
            assert_eq!(state, LockState::Unlocked { held: Held::Secrets }, "from {start:?}");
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
        let listed = |holds_secrets| Some(Ok(Seen::Listed { holds_secrets }));
        let (resolved, events) = after_read(&want, locked(listed(true)));
        assert_eq!(reasons(&resolved), [UnsetReason::Locked]);
        assert_eq!(events, [LockEvent::Read(ReadFound::Locked { held: Held::Secrets })]);
        let (resolved, events) = after_read(&want, locked(listed(false)));
        assert_eq!(reasons(&resolved), [UnsetReason::NotInStore], "no secret set: it doesn't exist");
        assert_eq!(events, [LockEvent::Read(ReadFound::Locked { held: Held::Empty })]);
        // Review S5: a locked store that wasn't listed. The flag says none:
        // the secret doesn't exist. No flag: the start's own mapping counts
        // as a secret held, and the start says locked.
        let (resolved, events) = after_read(&want, locked(Some(Ok(Seen::Locked { flag: Some(false) }))));
        assert_eq!(reasons(&resolved), [UnsetReason::NotInStore]);
        assert_eq!(events, [LockEvent::Read(ReadFound::Locked { held: Held::Empty })]);
        let (resolved, events) = after_read(&want, locked(Some(Ok(Seen::Locked { flag: None }))));
        assert_eq!(reasons(&resolved), [UnsetReason::Locked]);
        assert_eq!(events, [LockEvent::Read(ReadFound::Locked { held: Held::Secrets })]);
        // Not asked: unknown, and the start says locked.
        let (resolved, events) = after_read(&want, locked(None));
        assert_eq!(reasons(&resolved), [UnsetReason::Locked]);
        assert_eq!(events, [LockEvent::Read(ReadFound::Locked { held: Held::Unknown })]);
        let (resolved, events) = after_read(&want, locked(Some(Err(StoreError::Unavailable(Unavailable::NoSecretService)))));
        assert_eq!(reasons(&resolved), [UnsetReason::Unavailable(Unavailable::NoSecretService)]);
        assert_eq!(events, [LockEvent::Read(ReadFound::NoStore(Unavailable::NoSecretService))]);

        let (resolved, events) = after_read(&want, Read::NoStore(Unavailable::NoSecretService));
        assert_eq!(reasons(&resolved), [UnsetReason::Unavailable(Unavailable::NoSecretService)]);
        assert_eq!(events, [LockEvent::Read(ReadFound::NoStore(Unavailable::NoSecretService))]);

        // A check came first: it tells what it found, then the read.
        let read = Read::Looked { looked_up: looked(&[("openai", Lookup::Missing)]), holds: listed(false), checked: true };
        let (resolved, events) = after_read(&want, read);
        assert_eq!(reasons(&resolved), [UnsetReason::NotInStore]);
        assert_eq!(events, [LockEvent::HoldsSecrets(Held::Empty), LockEvent::Read(ReadFound::Open)]);

        // Only unreadable answers tell nothing.
        let read = Read::Looked { looked_up: looked(&[("openai", Lookup::Unreadable("x".into()))]), holds: None, checked: false };
        assert_eq!(after_read(&want, read).1, Vec::new());
    }

    #[test]
    fn waiters_are_answered_once_the_prompt_has() {
        let ok = LockState::Unlocked { held: Held::Empty };
        assert_eq!(waiter_answer(&ok, &LockEvent::UnlockSucceeded), Some(Ok(())));
        assert_eq!(waiter_answer(&LockState::Unlocking { held: Held::Empty }, &LockEvent::FirstSecretAsked), None);
        assert_eq!(waiter_answer(&LockState::CheckingFirst, &LockEvent::FirstSecretAsked), None);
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
        assert_eq!(write_route(&LockState::Unlocked { held: Held::Secrets }), WriteRoute::Write);
        assert_eq!(write_route(&EMPTY), WriteRoute::UnlockFirst);
        assert_eq!(write_route(&UNKNOWN), WriteRoute::UnlockFirst, "the ask checks first");
        assert_eq!(write_route(&HELD), WriteRoute::Refuse(StoreError::Locked));
        assert_eq!(write_route(&LockState::Unlocking { held: Held::Empty }), WriteRoute::Refuse(StoreError::Locked));
        assert_eq!(
            write_route(&LockState::Unavailable(Unavailable::NoSecretService)),
            WriteRoute::Refuse(StoreError::Unavailable(Unavailable::NoSecretService))
        );
        assert_eq!(carries_out(&LockState::Unlocked { held: Held::Empty }), Ok(()));
        for locked in [EMPTY, HELD, UNKNOWN, LockState::CheckingFirst, LockState::Unlocking { held: Held::Secrets }] {
            assert_eq!(carries_out(&locked), Err(StoreError::Locked));
        }
        assert!(matches!(carries_out(&LockState::Unavailable(Unavailable::Unsupported)), Err(StoreError::Unavailable(_))));
    }
}
