//! The one lock of an instance's secrets (OpenSpec change `env-secrets`,
//! decision 2): its state, the events that move it and the effects each
//! move asks of the shell ([`step`]), and how the store's answers read to
//! it ([`unlock_event`], [`store_locked`], [`waiter_answer`]).
//!
//! Pure and GPUI-free: the `Secrets` entity feeds it events and applies
//! the effects (`fcis R1`). Every state handles every event, with no
//! wildcard arm (`railway R3`).

use super::plan::UnsetReason;
use super::store::StoreError;

/// One start that waits on the lock, as the `Secrets` entity numbers them.
/// Never reused within a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StartId(pub u64);

/// Why there is no store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unavailable {
    /// Linux: no program owns the Secret Service's name, and none can be
    /// started for it.
    NoSecretService,
    /// Windows: no Hello PIN or biometric, or no key credential support.
    NoWindowsHello,
    /// The store answered with a failure Brindle can't use it past.
    #[cfg_attr(not(windows), allow(dead_code, reason = "the Windows store's"))]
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

/// The lock's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockState {
    /// No unlock yet in this run, since the workstation locked, or since
    /// the store was found locked with no start waiting: the next start
    /// that needs a secret asks for one.
    Locked,
    /// One unlock prompt shows, and `waiting` starts wait for it.
    Unlocking { waiting: Vec<StartId> },
    /// The last prompt was dismissed or failed: starts go without their
    /// secrets, and only an asked unlock (the warning's Unlock, the
    /// palette's Unlock Secrets) prompts again. A sub-state of locked.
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
    /// A check without a prompt found the store there.
    StoreFound,
    /// The settings' Secrets section opened: check again, without a
    /// prompt, whether a store that wasn't there is now.
    RecheckAsked,
    /// A read found the store locked although the lock said it was open:
    /// the provider locked it itself (an idle lock, a locker that doesn't
    /// tell logind, the person in the provider's own window), or Windows
    /// forgot its key. `waiting` starts wait for an unlock again;
    /// `again` starts already waited once for this and go without.
    StoreLocked { waiting: Vec<StartId>, again: Vec<StartId> },
    WorkstationLocked,
}

/// The window warning secrets put up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowWarning {
    /// Secrets are locked after a prompt that didn't unlock: it offers
    /// Unlock.
    Locked(UnlockFailure),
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
    /// Show the store's unlock prompt (which also finds a store that has
    /// come or gone since the last check).
    ShowPrompt,
    /// Check, without a prompt, whether the store is there.
    Recheck,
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

    /// Whether the command palette and the window warning offer Unlock
    /// Secrets: while locked and no prompt shows, or while the store isn't
    /// there for a reason that can pass (it checks again).
    pub fn offers_unlock(&self) -> bool {
        match self {
            Self::Locked | Self::Refused(_) => true,
            Self::Unavailable(why) => why.passes(),
            Self::Unlocking { .. } | Self::Unlocked => false,
        }
    }
}

/// `ids` released without their secrets for `reason`, when there are any.
fn without(ids: Vec<StartId>, reason: UnsetReason) -> Option<Effect> {
    (!ids.is_empty()).then_some(Effect::ReleaseWithout(ids, reason))
}

/// The state after a read found the store locked while the lock wasn't
/// refused: the waiting starts wait for one prompt, or the lock is merely
/// locked again when none waits (no prompt for nobody).
fn relock(waiting: Vec<StartId>, again: Vec<StartId>, mut effects: Vec<Effect>) -> (LockState, Vec<Effect>) {
    effects.extend(without(again, UnsetReason::Locked));
    if waiting.is_empty() {
        (LockState::Locked, effects)
    } else {
        effects.insert(0, Effect::ShowPrompt);
        (LockState::Unlocking { waiting }, effects)
    }
}

/// The state after `event`, and what the shell does about it.
pub fn step(state: LockState, event: LockEvent) -> (LockState, Vec<Effect>) {
    use Effect::{ClearWarning, Recheck, Release, ReleaseWithout, ShowPrompt, Warn};
    match (state, event) {
        (LockState::Locked, LockEvent::StartNeeds(id)) => (LockState::Unlocking { waiting: vec![id] }, vec![ShowPrompt]),
        (LockState::Locked, LockEvent::UnlockAsked) => (LockState::Unlocking { waiting: Vec::new() }, vec![ShowPrompt]),
        // No prompt shows: an answer for one is stale.
        (LockState::Locked, LockEvent::UnlockSucceeded | LockEvent::UnlockFailed(_)) => (LockState::Locked, Vec::new()),
        (LockState::Locked, LockEvent::NoStore(why)) => (LockState::Unavailable(why), Vec::new()),
        (LockState::Locked, LockEvent::StoreFound | LockEvent::RecheckAsked | LockEvent::WorkstationLocked) => {
            (LockState::Locked, Vec::new())
        }
        (LockState::Locked, LockEvent::StoreLocked { waiting, again }) => relock(waiting, again, Vec::new()),

        (LockState::Unlocking { mut waiting }, LockEvent::StartNeeds(id)) => {
            waiting.push(id);
            (LockState::Unlocking { waiting }, Vec::new())
        }
        // One prompt, however many ask.
        (LockState::Unlocking { waiting }, LockEvent::UnlockAsked | LockEvent::StoreFound | LockEvent::RecheckAsked) => {
            (LockState::Unlocking { waiting }, Vec::new())
        }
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
        // the lock. Should the store be locked again by the time the
        // released starts read it (Windows forgets its key once the
        // prompt's unlock is done), the reads say so and ask again.
        (LockState::Unlocking { waiting }, LockEvent::WorkstationLocked) => (LockState::Unlocking { waiting }, Vec::new()),
        (LockState::Unlocking { mut waiting }, LockEvent::StoreLocked { waiting: more, again }) => {
            waiting.extend(more);
            (LockState::Unlocking { waiting }, without(again, UnsetReason::Locked).into_iter().collect())
        }

        (LockState::Refused(failure), LockEvent::StartNeeds(id)) => {
            (LockState::Refused(failure), vec![ReleaseWithout(vec![id], UnsetReason::Locked)])
        }
        (LockState::Refused(_), LockEvent::UnlockAsked) => (LockState::Unlocking { waiting: Vec::new() }, vec![ShowPrompt]),
        (
            LockState::Refused(failure),
            LockEvent::UnlockSucceeded | LockEvent::UnlockFailed(_) | LockEvent::StoreFound | LockEvent::RecheckAsked,
        ) => (LockState::Refused(failure), Vec::new()),
        (LockState::Refused(_), LockEvent::NoStore(why)) => {
            (LockState::Unavailable(why.clone()), vec![Warn(WindowWarning::Unavailable(why))])
        }
        // The next start asks again; the warning's Unlock still works.
        (LockState::Refused(_), LockEvent::WorkstationLocked) => (LockState::Locked, Vec::new()),
        // Refused already: the starts go without, with no prompt.
        (LockState::Refused(failure), LockEvent::StoreLocked { mut waiting, again }) => {
            waiting.extend(again);
            (LockState::Refused(failure), without(waiting, UnsetReason::Locked).into_iter().collect())
        }

        (LockState::Unlocked, LockEvent::StartNeeds(id)) => (LockState::Unlocked, vec![Release(vec![id])]),
        (
            LockState::Unlocked,
            LockEvent::UnlockAsked
            | LockEvent::UnlockSucceeded
            | LockEvent::UnlockFailed(_)
            | LockEvent::StoreFound
            | LockEvent::RecheckAsked,
        ) => (LockState::Unlocked, Vec::new()),
        (LockState::Unlocked, LockEvent::NoStore(why)) => {
            (LockState::Unavailable(why.clone()), vec![Warn(WindowWarning::Unavailable(why))])
        }
        (LockState::Unlocked, LockEvent::WorkstationLocked) => (LockState::Locked, Vec::new()),
        (LockState::Unlocked, LockEvent::StoreLocked { waiting, again }) => relock(waiting, again, Vec::new()),

        // A reason that can pass is checked again by the prompt itself,
        // which finds the store or says why not; one that can't goes
        // without at once.
        (LockState::Unavailable(why), LockEvent::StartNeeds(id)) if why.passes() => {
            (LockState::Unlocking { waiting: vec![id] }, vec![ShowPrompt])
        }
        (LockState::Unavailable(why), LockEvent::StartNeeds(id)) => (
            LockState::Unavailable(why.clone()),
            vec![ReleaseWithout(vec![id], UnsetReason::Unavailable(why.clone())), Warn(WindowWarning::Unavailable(why))],
        ),
        (LockState::Unavailable(why), LockEvent::UnlockAsked) if why.passes() => {
            (LockState::Unlocking { waiting: Vec::new() }, vec![ShowPrompt])
        }
        (LockState::Unavailable(why), LockEvent::RecheckAsked) if why.passes() => (LockState::Unavailable(why), vec![Recheck]),
        (
            LockState::Unavailable(why),
            LockEvent::UnlockAsked
            | LockEvent::RecheckAsked
            | LockEvent::UnlockSucceeded
            | LockEvent::UnlockFailed(_)
            | LockEvent::WorkstationLocked,
        ) => (LockState::Unavailable(why), Vec::new()),
        (LockState::Unavailable(_), LockEvent::NoStore(why)) => (LockState::Unavailable(why), Vec::new()),
        (LockState::Unavailable(_), LockEvent::StoreFound) => (LockState::Locked, vec![ClearWarning]),
        // It answered, so it is there after all.
        (LockState::Unavailable(_), LockEvent::StoreLocked { waiting, again }) => relock(waiting, again, vec![ClearWarning]),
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

/// What a check without a prompt is to the lock.
pub fn check_event(outcome: Result<(), Unavailable>) -> LockEvent {
    match outcome {
        Ok(()) => LockEvent::StoreFound,
        Err(why) => LockEvent::NoStore(why),
    }
}

/// The event for starts whose reads found the store locked, each with
/// whether it already waited once for that: a start waits for one more
/// unlock, and after that goes without, so a store that keeps saying it
/// is open while refusing reads can't prompt forever.
pub fn store_locked(starts: impl IntoIterator<Item = (StartId, bool)>) -> LockEvent {
    let (again, waiting): (Vec<_>, Vec<_>) = starts.into_iter().partition(|(_, waited)| *waited);
    LockEvent::StoreLocked {
        waiting: waiting.into_iter().map(|(id, _)| id).collect(),
        again: again.into_iter().map(|(id, _)| id).collect(),
    }
}

/// What the settings' calls that wait for the unlock are answered once the
/// lock has settled: open (`Ok`), or why not; `None` while it hasn't
/// settled (no prompt has answered yet).
pub fn waiter_answer(state: &LockState) -> Option<Result<(), StoreError>> {
    match state {
        LockState::Unlocked => Some(Ok(())),
        LockState::Refused(UnlockFailure::Dismissed) => Some(Err(StoreError::Dismissed)),
        LockState::Refused(UnlockFailure::Failed(why)) => Some(Err(StoreError::Failed(why.clone()))),
        LockState::Unavailable(why) => Some(Err(StoreError::Unavailable(why.clone()))),
        LockState::Locked | LockState::Unlocking { .. } => None,
    }
}

/// Whether a read that may not prompt (a background limit read, which no
/// person asked for) may read the store now, or goes without its secrets
/// and why: only while unlocked does it read; locked, waiting on a prompt
/// or refused, it never asks for one.
pub fn quiet_read(state: &LockState) -> Option<UnsetReason> {
    match state {
        LockState::Unlocked => None,
        LockState::Locked | LockState::Unlocking { .. } | LockState::Refused(_) => Some(UnsetReason::Locked),
        LockState::Unavailable(why) => Some(UnsetReason::Unavailable(why.clone())),
    }
}

/// Whether a settings write that failed with `error` asks for the unlock
/// and tries once more: the store was found locked behind the lock's back.
pub fn asks_again(error: &StoreError) -> bool {
    match error {
        StoreError::Locked => true,
        StoreError::Unavailable(_) | StoreError::Dismissed | StoreError::Undecryptable | StoreError::Failed(_) => false,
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

    /// B1: the store locked itself while the lock said open. The starts
    /// whose reads found it locked wait for one prompt, and the lock is no
    /// longer open, so the palette offers Unlock Secrets again.
    #[test]
    fn a_store_found_locked_while_unlocked_asks_once_for_the_waiting_starts() {
        let found = LockEvent::StoreLocked { waiting: vec![A, B], again: Vec::new() };
        let (state, effects) = step(LockState::Unlocked, found);
        assert_eq!(state, LockState::Unlocking { waiting: vec![A, B] });
        assert_eq!(effects, [Effect::ShowPrompt]);
        // A second read finding it locked joins the prompt that shows.
        let (state, effects) = step(state, LockEvent::StoreLocked { waiting: vec![C], again: Vec::new() });
        assert_eq!(state, LockState::Unlocking { waiting: vec![A, B, C] });
        assert_eq!(effects, []);
        let (state, effects) = step(state, LockEvent::UnlockSucceeded);
        assert_eq!((state, effects), (LockState::Unlocked, vec![Effect::Release(vec![A, B, C]), Effect::ClearWarning]));
    }

    /// The settings found the store locked with no start waiting: locked
    /// again, no prompt, and Unlock offered (and working).
    #[test]
    fn a_store_found_locked_with_no_start_waiting_is_locked_without_a_prompt() {
        let found = LockEvent::StoreLocked { waiting: Vec::new(), again: Vec::new() };
        let (state, effects) = step(LockState::Unlocked, found);
        assert_eq!((state.clone(), effects), (LockState::Locked, Vec::new()));
        assert!(state.offers_unlock());
        assert_eq!(step(state, LockEvent::UnlockAsked).1, [Effect::ShowPrompt]);
    }

    /// A start that already waited once for a store found locked goes
    /// without rather than prompting again; while refused, every start
    /// found locked goes without.
    #[test]
    fn a_start_found_locked_twice_goes_without() {
        let (state, effects) = step(LockState::Unlocked, LockEvent::StoreLocked { waiting: vec![B], again: vec![A] });
        assert_eq!(state, LockState::Unlocking { waiting: vec![B] });
        assert_eq!(effects, [Effect::ShowPrompt, Effect::ReleaseWithout(vec![A], UnsetReason::Locked)]);
        let refused = LockState::Refused(UnlockFailure::Dismissed);
        let (state, effects) = step(refused.clone(), LockEvent::StoreLocked { waiting: vec![B], again: vec![A] });
        assert_eq!(state, refused);
        assert_eq!(effects, [Effect::ReleaseWithout(vec![B, A], UnsetReason::Locked)]);
        assert_eq!(
            store_locked([(A, true), (B, false), (C, false)]),
            LockEvent::StoreLocked { waiting: vec![B, C], again: vec![A] }
        );
    }

    /// The Windows race: the workstation locks while the prompt's unlock is
    /// under way, so the key it made is forgotten. The prompt still
    /// releases its starts, whose reads then find the store locked and ask
    /// again: never Unlocked with no key for good.
    #[test]
    fn a_workstation_lock_during_the_prompt_ends_in_a_second_prompt_not_a_stuck_lock() {
        let (state, effects) = run(
            LockState::Unlocking { waiting: vec![A] },
            vec![LockEvent::WorkstationLocked, LockEvent::UnlockSucceeded],
        );
        assert_eq!((state.clone(), effects), (LockState::Unlocked, vec![Effect::Release(vec![A]), Effect::ClearWarning]));
        let (state, effects) = step(state, store_locked([(A, false)]));
        assert_eq!((state, effects), (LockState::Unlocking { waiting: vec![A] }, vec![Effect::ShowPrompt]));
    }

    #[test]
    fn a_start_while_the_store_cant_be_there_goes_without_and_warns_with_no_unlock() {
        let unsupported = LockState::Unavailable(Unavailable::Unsupported);
        let (state, effects) = step(unsupported.clone(), LockEvent::StartNeeds(A));
        assert_eq!(state, unsupported);
        assert_eq!(
            effects,
            [
                Effect::ReleaseWithout(vec![A], UnsetReason::Unavailable(Unavailable::Unsupported)),
                Effect::Warn(WindowWarning::Unavailable(Unavailable::Unsupported)),
            ]
        );
        assert!(!WindowWarning::Unavailable(Unavailable::Unsupported).offers_unlock());
        assert!(!state.offers_unlock() && !state.waits());
        assert_eq!(step(state.clone(), LockEvent::UnlockAsked), (state.clone(), Vec::new()));
        assert_eq!(step(state.clone(), LockEvent::RecheckAsked), (state, Vec::new()));
    }

    /// S1: a store missing for a reason that can pass is checked again by
    /// the next start that needs a secret (through the prompt, which finds
    /// it or says why not), by Unlock, and by the settings' section.
    #[test]
    fn a_store_missing_for_a_passing_reason_is_checked_again_on_demand() {
        for why in [Unavailable::NoSecretService, Unavailable::NoWindowsHello, Unavailable::StoreFailed("x".into())] {
            let missing = LockState::Unavailable(why.clone());
            assert!(missing.offers_unlock() && !missing.waits());
            assert!(WindowWarning::Unavailable(why.clone()).offers_unlock());
            let (state, effects) = step(missing.clone(), LockEvent::StartNeeds(A));
            assert_eq!((state, effects), (LockState::Unlocking { waiting: vec![A] }, vec![Effect::ShowPrompt]));
            let (state, effects) = step(missing.clone(), LockEvent::UnlockAsked);
            assert_eq!((state, effects), (LockState::Unlocking { waiting: Vec::new() }, vec![Effect::ShowPrompt]));
            let (state, effects) = step(missing.clone(), LockEvent::RecheckAsked);
            assert_eq!((state, effects), (missing.clone(), vec![Effect::Recheck]));
            // Found: locked, and the warning goes.
            assert_eq!(step(missing.clone(), LockEvent::StoreFound), (LockState::Locked, vec![Effect::ClearWarning]));
        }
        // Still missing when the prompt tried: the start goes without.
        let (state, effects) = step(LockState::Unlocking { waiting: vec![A] }, LockEvent::NoStore(Unavailable::NoSecretService));
        assert_eq!(state, LockState::Unavailable(Unavailable::NoSecretService));
        assert_eq!(effects[0], Effect::ReleaseWithout(vec![A], UnsetReason::Unavailable(Unavailable::NoSecretService)));
        // A check while not missing changes nothing.
        for state in [LockState::Locked, LockState::Unlocked, LockState::Refused(UnlockFailure::Dismissed)] {
            assert_eq!(step(state.clone(), LockEvent::RecheckAsked), (state.clone(), Vec::new()));
            assert_eq!(step(state.clone(), LockEvent::StoreFound), (state, Vec::new()));
        }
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
        assert!(offered(LockState::Unavailable(Unavailable::NoSecretService)));
    }

    #[test]
    fn an_unlocks_outcome_reads_as_its_event() {
        assert_eq!(unlock_event(Ok(())), LockEvent::UnlockSucceeded);
        assert_eq!(unlock_event(Err(StoreError::Dismissed)), LockEvent::UnlockFailed(UnlockFailure::Dismissed));
        assert_eq!(
            unlock_event(Err(StoreError::Unavailable(Unavailable::NoWindowsHello))),
            LockEvent::NoStore(Unavailable::NoWindowsHello)
        );
        assert!(matches!(unlock_event(Err(StoreError::Failed("x".into()))), LockEvent::UnlockFailed(UnlockFailure::Failed(_))));
        assert_eq!(check_event(Ok(())), LockEvent::StoreFound);
        assert_eq!(check_event(Err(Unavailable::NoSecretService)), LockEvent::NoStore(Unavailable::NoSecretService));
    }

    #[test]
    fn the_settings_waiters_are_answered_once_the_lock_settles() {
        assert_eq!(waiter_answer(&LockState::Unlocked), Some(Ok(())));
        assert_eq!(waiter_answer(&LockState::Refused(UnlockFailure::Dismissed)), Some(Err(StoreError::Dismissed)));
        assert_eq!(
            waiter_answer(&LockState::Refused(UnlockFailure::Failed("x".into()))),
            Some(Err(StoreError::Failed("x".into())))
        );
        assert_eq!(
            waiter_answer(&LockState::Unavailable(Unavailable::Unsupported)),
            Some(Err(StoreError::Unavailable(Unavailable::Unsupported)))
        );
        assert_eq!(waiter_answer(&LockState::Locked), None);
        assert_eq!(waiter_answer(&LockState::Unlocking { waiting: Vec::new() }), None);
        assert!(asks_again(&StoreError::Locked));
        // S6: a background limit read reads only while unlocked, and never
        // prompts.
        assert_eq!(quiet_read(&LockState::Unlocked), None);
        for locked in [LockState::Locked, LockState::Unlocking { waiting: vec![A] }, LockState::Refused(UnlockFailure::Dismissed)] {
            assert_eq!(quiet_read(&locked), Some(UnsetReason::Locked));
        }
        assert_eq!(
            quiet_read(&LockState::Unavailable(Unavailable::NoSecretService)),
            Some(UnsetReason::Unavailable(Unavailable::NoSecretService))
        );
        assert!(!asks_again(&StoreError::Dismissed) && !asks_again(&StoreError::Failed("x".into())));
    }
}
