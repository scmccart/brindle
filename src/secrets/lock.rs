//! The one lock of an instance's secrets (OpenSpec change `env-secrets`,
//! decision 2): its state, the events that move it and the effects each
//! move asks of the shell ([`step`]).
//!
//! Pure and GPUI-free: the `Secrets` entity feeds it events and applies
//! the effects (`fcis R1`). Every state handles every event, with no
//! wildcard arm (`railway R3`).

use super::plan::UnsetReason;

/// One start that waits on the lock, as the `Secrets` entity numbers them.
/// Never reused within a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StartId(pub u64);

/// Why there is no store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unavailable {
    /// Linux: no program owns the Secret Service's name.
    NoSecretService,
    /// Windows: no Hello PIN or biometric, or no key credential support.
    NoWindowsHello,
    /// The store answered with a failure Brindle can't use it past.
    #[cfg_attr(not(windows), allow(dead_code, reason = "the Windows store's"))]
    StoreFailed(String),
    /// This platform has no store Brindle uses.
    Unsupported,
}

/// How an unlock prompt ended without unlocking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnlockFailure {
    Dismissed,
    Failed(String),
}

/// The lock's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockState {
    /// No unlock yet in this run, or since the workstation locked: the next
    /// start that needs a secret asks for one.
    Locked,
    /// One unlock prompt shows, and `waiting` starts wait for it.
    Unlocking { waiting: Vec<StartId> },
    /// The last prompt was dismissed or failed: starts go without their
    /// secrets, and only an asked unlock (the warning's Unlock, the
    /// palette's Unlock Secrets) prompts again.
    Refused(UnlockFailure),
    Unlocked,
    Unavailable(Unavailable),
}

/// What happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockEvent {
    /// A start needs a secret.
    StartNeeds(StartId),
    /// The person asked for an unlock.
    UnlockAsked,
    UnlockSucceeded,
    UnlockFailed(UnlockFailure),
    /// The store isn't there, found when it was checked or when an unlock
    /// tried it.
    NoStore(Unavailable),
    WorkstationLocked,
}

/// The window warning secrets put up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowWarning {
    /// Secrets are locked after a prompt that didn't unlock: it offers
    /// Unlock.
    Locked(UnlockFailure),
    /// There is no store: it names why, and offers nothing.
    Unavailable(Unavailable),
}

impl WindowWarning {
    /// Whether the warning offers an Unlock action.
    #[cfg(test)]
    pub fn offers_unlock(&self) -> bool {
        match self {
            Self::Locked(_) => true,
            Self::Unavailable(_) => false,
        }
    }
}

/// What the shell does after a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Show the store's unlock prompt.
    ShowPrompt,
    /// These starts may read the store now.
    Release(Vec<StartId>),
    /// These starts go ahead without their secrets, for this reason.
    ReleaseWithout(Vec<StartId>, UnsetReason),
    Warn(WindowWarning),
    ClearWarning,
}

impl LockState {
    /// Whether a start that needs a secret now waits for an unlock.
    pub fn waits(&self) -> bool {
        match self {
            Self::Locked | Self::Unlocking { .. } => true,
            Self::Refused(_) | Self::Unlocked | Self::Unavailable(_) => false,
        }
    }

    /// Whether the command palette offers Unlock Secrets: while locked and
    /// no prompt shows.
    pub fn offers_unlock(&self) -> bool {
        match self {
            Self::Locked | Self::Refused(_) => true,
            Self::Unlocking { .. } | Self::Unlocked | Self::Unavailable(_) => false,
        }
    }
}

/// The state after `event`, and what the shell does about it.
pub fn step(state: LockState, event: LockEvent) -> (LockState, Vec<Effect>) {
    use Effect::{ClearWarning, Release, ReleaseWithout, ShowPrompt, Warn};
    match (state, event) {
        (LockState::Locked, LockEvent::StartNeeds(id)) => (LockState::Unlocking { waiting: vec![id] }, vec![ShowPrompt]),
        (LockState::Locked, LockEvent::UnlockAsked) => (LockState::Unlocking { waiting: Vec::new() }, vec![ShowPrompt]),
        // No prompt shows: an answer for one is stale.
        (LockState::Locked, LockEvent::UnlockSucceeded | LockEvent::UnlockFailed(_)) => (LockState::Locked, Vec::new()),
        (LockState::Locked, LockEvent::NoStore(why)) => (LockState::Unavailable(why), Vec::new()),
        (LockState::Locked, LockEvent::WorkstationLocked) => (LockState::Locked, Vec::new()),

        (LockState::Unlocking { mut waiting }, LockEvent::StartNeeds(id)) => {
            waiting.push(id);
            (LockState::Unlocking { waiting }, Vec::new())
        }
        // One prompt, however many ask.
        (LockState::Unlocking { waiting }, LockEvent::UnlockAsked) => (LockState::Unlocking { waiting }, Vec::new()),
        (LockState::Unlocking { waiting }, LockEvent::UnlockSucceeded) => {
            (LockState::Unlocked, vec![Release(waiting), ClearWarning])
        }
        (LockState::Unlocking { waiting }, LockEvent::UnlockFailed(failure)) => (
            LockState::Refused(failure.clone()),
            vec![ReleaseWithout(waiting, UnsetReason::Locked), Warn(WindowWarning::Locked(failure))],
        ),
        (LockState::Unlocking { waiting }, LockEvent::NoStore(why)) => (
            LockState::Unavailable(why.clone()),
            vec![ReleaseWithout(waiting, UnsetReason::Unavailable(why.clone())), Warn(WindowWarning::Unavailable(why))],
        ),
        // The prompt that shows still answers; what it unlocks came after
        // the lock.
        (LockState::Unlocking { waiting }, LockEvent::WorkstationLocked) => (LockState::Unlocking { waiting }, Vec::new()),

        (LockState::Refused(failure), LockEvent::StartNeeds(id)) => {
            (LockState::Refused(failure), vec![ReleaseWithout(vec![id], UnsetReason::Locked)])
        }
        (LockState::Refused(_), LockEvent::UnlockAsked) => (LockState::Unlocking { waiting: Vec::new() }, vec![ShowPrompt]),
        (LockState::Refused(failure), LockEvent::UnlockSucceeded | LockEvent::UnlockFailed(_)) => {
            (LockState::Refused(failure), Vec::new())
        }
        (LockState::Refused(_), LockEvent::NoStore(why)) => {
            (LockState::Unavailable(why.clone()), vec![Warn(WindowWarning::Unavailable(why))])
        }
        // The next start asks again; the warning's Unlock still works.
        (LockState::Refused(_), LockEvent::WorkstationLocked) => (LockState::Locked, Vec::new()),

        (LockState::Unlocked, LockEvent::StartNeeds(id)) => (LockState::Unlocked, vec![Release(vec![id])]),
        (LockState::Unlocked, LockEvent::UnlockAsked | LockEvent::UnlockSucceeded | LockEvent::UnlockFailed(_)) => {
            (LockState::Unlocked, Vec::new())
        }
        (LockState::Unlocked, LockEvent::NoStore(why)) => {
            (LockState::Unavailable(why.clone()), vec![Warn(WindowWarning::Unavailable(why))])
        }
        (LockState::Unlocked, LockEvent::WorkstationLocked) => (LockState::Locked, Vec::new()),

        (LockState::Unavailable(why), LockEvent::StartNeeds(id)) => (
            LockState::Unavailable(why.clone()),
            vec![ReleaseWithout(vec![id], UnsetReason::Unavailable(why.clone())), Warn(WindowWarning::Unavailable(why))],
        ),
        (
            LockState::Unavailable(why),
            LockEvent::UnlockAsked | LockEvent::UnlockSucceeded | LockEvent::UnlockFailed(_) | LockEvent::WorkstationLocked,
        ) => (LockState::Unavailable(why), Vec::new()),
        (LockState::Unavailable(_), LockEvent::NoStore(why)) => (LockState::Unavailable(why), Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(mut state: LockState, events: Vec<LockEvent>) -> (LockState, Vec<Effect>) {
        let mut effects = Vec::new();
        for event in events {
            let (next, done) = step(state, event);
            state = next;
            effects.extend(done);
        }
        (state, effects)
    }

    const A: StartId = StartId(1);
    const B: StartId = StartId(2);
    const C: StartId = StartId(3);

    #[test]
    fn many_starts_get_one_prompt_and_are_released_together() {
        let needs = |id| LockEvent::StartNeeds(id);
        let (state, effects) = run(LockState::Locked, vec![needs(A), needs(B), LockEvent::UnlockAsked, needs(C)]);
        assert_eq!(state, LockState::Unlocking { waiting: vec![A, B, C] });
        assert_eq!(effects, [Effect::ShowPrompt]);
        let (state, effects) = step(state, LockEvent::UnlockSucceeded);
        assert_eq!(state, LockState::Unlocked);
        assert_eq!(effects, [Effect::Release(vec![A, B, C]), Effect::ClearWarning]);
    }

    #[test]
    fn a_dismissal_releases_every_waiting_start_without_secrets_and_warns() {
        let (state, effects) =
            run(LockState::Locked, vec![LockEvent::StartNeeds(A), LockEvent::StartNeeds(B), LockEvent::UnlockFailed(UnlockFailure::Dismissed)]);
        assert_eq!(state, LockState::Refused(UnlockFailure::Dismissed));
        assert_eq!(
            effects,
            [
                Effect::ShowPrompt,
                Effect::ReleaseWithout(vec![A, B], UnsetReason::Locked),
                Effect::Warn(WindowWarning::Locked(UnlockFailure::Dismissed)),
            ]
        );
        assert!(WindowWarning::Locked(UnlockFailure::Dismissed).offers_unlock());
        // Later starts go ahead without, with no prompt.
        let (state, effects) = step(state, LockEvent::StartNeeds(C));
        assert_eq!(effects, [Effect::ReleaseWithout(vec![C], UnsetReason::Locked)]);
        assert!(state.offers_unlock() && !state.waits());
    }

    #[test]
    fn unlock_from_the_warning_prompts_and_clears_it() {
        let refused = LockState::Refused(UnlockFailure::Dismissed);
        let (state, effects) = step(refused, LockEvent::UnlockAsked);
        assert_eq!(state, LockState::Unlocking { waiting: Vec::new() });
        assert_eq!(effects, [Effect::ShowPrompt]);
        let (state, effects) = step(state, LockEvent::UnlockSucceeded);
        assert_eq!((state, effects), (LockState::Unlocked, vec![Effect::Release(Vec::new()), Effect::ClearWarning]));
    }

    #[test]
    fn a_workstation_lock_relocks_so_the_next_start_prompts() {
        let (state, effects) = run(LockState::Unlocked, vec![LockEvent::WorkstationLocked, LockEvent::StartNeeds(A)]);
        assert_eq!(state, LockState::Unlocking { waiting: vec![A] });
        assert_eq!(effects, [Effect::ShowPrompt]);
        assert_eq!(step(LockState::Refused(UnlockFailure::Dismissed), LockEvent::WorkstationLocked).0, LockState::Locked);
        // A prompt showing still answers.
        let (state, _) = step(LockState::Unlocking { waiting: vec![A] }, LockEvent::WorkstationLocked);
        assert_eq!(state, LockState::Unlocking { waiting: vec![A] });
    }

    #[test]
    fn a_start_while_unavailable_goes_without_and_warns_with_no_unlock() {
        let (state, effects) = step(LockState::Unavailable(Unavailable::NoSecretService), LockEvent::StartNeeds(A));
        assert_eq!(state, LockState::Unavailable(Unavailable::NoSecretService));
        assert_eq!(
            effects,
            [
                Effect::ReleaseWithout(vec![A], UnsetReason::Unavailable(Unavailable::NoSecretService)),
                Effect::Warn(WindowWarning::Unavailable(Unavailable::NoSecretService)),
            ]
        );
        assert!(!WindowWarning::Unavailable(Unavailable::NoSecretService).offers_unlock());
        assert!(!state.offers_unlock() && !state.waits());
        assert_eq!(step(state.clone(), LockEvent::UnlockAsked), (state, Vec::new()));
    }

    #[test]
    fn a_missing_store_found_by_the_prompt_releases_the_waiting_starts() {
        let (state, effects) = step(LockState::Unlocking { waiting: vec![A] }, LockEvent::NoStore(Unavailable::NoWindowsHello));
        assert_eq!(state, LockState::Unavailable(Unavailable::NoWindowsHello));
        assert_eq!(
            effects,
            [
                Effect::ReleaseWithout(vec![A], UnsetReason::Unavailable(Unavailable::NoWindowsHello)),
                Effect::Warn(WindowWarning::Unavailable(Unavailable::NoWindowsHello)),
            ]
        );
        // Found at the check, before any start: no warning yet.
        assert_eq!(step(LockState::Locked, LockEvent::NoStore(Unavailable::Unsupported)).1, Vec::new());
    }

    #[test]
    fn a_locked_instance_with_no_start_shows_no_prompt_and_stale_answers_change_nothing() {
        for event in [LockEvent::WorkstationLocked, LockEvent::UnlockSucceeded, LockEvent::UnlockFailed(UnlockFailure::Dismissed)] {
            assert_eq!(step(LockState::Locked, event), (LockState::Locked, Vec::new()));
        }
        let unlocked = step(LockState::Unlocked, LockEvent::StartNeeds(A));
        assert_eq!(unlocked, (LockState::Unlocked, vec![Effect::Release(vec![A])]));
    }

    #[test]
    fn the_palette_offers_unlock_only_while_locked_and_no_prompt_shows() {
        let offered = |state: LockState| state.offers_unlock();
        assert!(offered(LockState::Locked));
        assert!(offered(LockState::Refused(UnlockFailure::Failed("x".into()))));
        assert!(!offered(LockState::Unlocking { waiting: Vec::new() }));
        assert!(!offered(LockState::Unlocked));
        assert!(!offered(LockState::Unavailable(Unavailable::Unsupported)));
    }
}
