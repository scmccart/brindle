//! Environment secrets (OpenSpec change `env-secrets`): a config entry names
//! a secret kept in the operating system's store, and a start looks its
//! value up and passes it to the program's environment, never writing it to
//! the config, the session file, a log or a checkpoint.
//!
//! - [`names`]: secret and variable names, parsed at the boundary, and the
//!   wiped value type.
//! - [`plan`]: which variables a start wants from the store, and how the
//!   answers fill them (pure).
//! - [`lock`]: the lock state machine one unlock prompt follows (pure).
//! - [`notices`]: the words of the tab lines and the window warning (pure).
//! - [`store`]: the store seam (Secret Service, Windows Hello and
//!   Credential Manager, or a test stand-in).
//! - [`session_lock`]: the workstation-lock seam.
//! - [`Secrets`]: the app's entity, which runs the store off the UI thread
//!   and applies what [`lock::step`] decides.

pub mod cli;
pub mod lock;
pub mod names;
pub mod notices;
pub mod plan;
pub mod session_lock;
pub mod store;

use std::collections::BTreeMap;

use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedReceiver;
use futures::channel::oneshot;
use gpui::{App, AppContext as _, Context, Entity, Global, Task};

use lock::{Effect, LockEvent, LockState, StartId, UnlockFailure, WindowWarning};
use names::{EnvVar, SecretName};
use plan::{Lookup, Resolved, UnsetReason};
use store::{Store, StoreError};

/// The instance's secrets: the one lock every window shares ([`lock`]),
/// the store, and the starts waiting on it. Store calls run on the
/// background executor (`process R13`); what to do next is
/// [`lock::step`]'s.
pub struct Secrets {
    state: LockState,
    store: Store,
    next: u64,
    pending: BTreeMap<StartId, Pending>,
    warning: Option<WindowWarning>,
    /// The unlock prompt, while one shows.
    prompt: Option<Task<()>>,
    /// The settings' calls that wait for the lock to open ([`Secrets::unlocked`]).
    unlock_waiters: Vec<oneshot::Sender<Result<Store, StoreError>>>,
    _watch: Task<()>,
    _availability: Task<()>,
}

/// A start waiting for its secrets: what it wants, and where its answer
/// goes.
struct Pending {
    wanted: Vec<(EnvVar, SecretName)>,
    answer: oneshot::Sender<Resolved>,
}

/// The installed [`Secrets`].
struct Installed(Entity<Secrets>);

impl Global for Installed {}

/// What [`Secrets::resolve`] gave a start: whether it waits for an unlock
/// (it shows the waiting line meanwhile), and its answer to come.
pub struct Resolution {
    pub waits: bool,
    pub answer: oneshot::Receiver<Resolved>,
}

impl Secrets {
    /// Makes the instance's secrets over `store`, checks in the background
    /// whether the store is there, and relocks at each item of `locks`
    /// (the workstation's locks, [`session_lock::watch`]).
    pub fn install(store: Store, locks: UnboundedReceiver<()>, cx: &mut App) -> Entity<Self> {
        let entity = cx.new(|cx: &mut Context<Self>| {
            let checking = store.clone();
            let check = cx.background_spawn(async move { checking.available() });
            let availability = cx.spawn(async move |this, cx| {
                if let Err(why) = check.await {
                    this.update(cx, |this, cx| this.feed(LockEvent::NoStore(why), cx)).ok();
                }
            });
            let watch = cx.spawn(async move |this, cx| {
                let mut locks = locks;
                while locks.next().await.is_some() {
                    if this.update(cx, |this, cx| this.workstation_locked(cx)).is_err() {
                        break;
                    }
                }
            });
            Self {
                state: LockState::Locked,
                store,
                next: 0,
                pending: BTreeMap::new(),
                warning: None,
                prompt: None,
                unlock_waiters: Vec::new(),
                _watch: watch,
                _availability: availability,
            }
        });
        cx.set_global(Installed(entity.clone()));
        entity
    }

    /// The installed secrets, if any.
    pub fn global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<Installed>().map(|installed| installed.0.clone())
    }

    /// Resolves `wanted` for a start: at once when the store is unlocked
    /// or can't be used, else after the one unlock every waiting start
    /// shares. Without installed secrets (a unit test's app) the start
    /// goes without them.
    pub fn resolve(wanted: Vec<(EnvVar, SecretName)>, cx: &mut App) -> Resolution {
        match Self::global(cx) {
            Some(secrets) => secrets.update(cx, |secrets, cx| secrets.wait_for(wanted, cx)),
            None => {
                let (send, answer) = oneshot::channel();
                let reason = UnsetReason::Unavailable(lock::Unavailable::Unsupported);
                let _ = send.send(plan::without(&wanted, &reason));
                Resolution { waits: false, answer }
            }
        }
    }

    /// Asks for the unlock: the warning's Unlock and the palette's Unlock
    /// Secrets.
    pub fn ask_unlock(cx: &mut App) {
        if let Some(secrets) = Self::global(cx) {
            secrets.update(cx, |secrets, cx| secrets.feed(LockEvent::UnlockAsked, cx));
        }
    }

    /// The `simulate_workstation_lock` debug action: a workstation lock,
    /// on the test stand-in only.
    pub fn simulate_workstation_lock(cx: &mut App) {
        if let Some(secrets) = Self::global(cx) {
            secrets.update(cx, |secrets, cx| {
                if secrets.store.as_stand_in().is_some() {
                    secrets.workstation_locked(cx);
                }
            });
        }
    }

    /// The lock's state: what the settings' Secrets section shows.
    pub fn state(&self) -> &LockState {
        &self.state
    }

    /// Asks for the unlock (the one prompt every waiting start shares) and
    /// answers with the store once it is open, or with why it isn't: the
    /// settings' Set and Delete need the store unlocked, and wait as a
    /// start does. Without installed secrets there is no store.
    pub fn unlocked(cx: &mut App) -> oneshot::Receiver<Result<Store, StoreError>> {
        match Self::global(cx) {
            Some(secrets) => secrets.update(cx, |secrets, cx| secrets.when_unlocked(cx)),
            None => {
                let (send, answer) = oneshot::channel();
                let _ = send.send(Err(StoreError::Unavailable(lock::Unavailable::Unsupported)));
                answer
            }
        }
    }

    /// The window warning, while one shows.
    pub fn warning(&self) -> Option<&WindowWarning> {
        self.warning.as_ref()
    }

    /// Whether Unlock Secrets is offered: locked, with no prompt showing.
    pub fn offers_unlock(&self) -> bool {
        self.state.offers_unlock()
    }

    /// The store: what the settings' Secrets section lists, off the UI
    /// thread, once the lock says it is open.
    pub fn store(&self) -> &Store {
        &self.store
    }

    fn when_unlocked(&mut self, cx: &mut Context<Self>) -> oneshot::Receiver<Result<Store, StoreError>> {
        let (send, answer) = oneshot::channel();
        self.unlock_waiters.push(send);
        self.feed(LockEvent::UnlockAsked, cx);
        answer
    }

    /// Answers the waiters for the unlock once the lock has settled: the
    /// store when it is open, why it isn't when the prompt was refused or
    /// there is no store.
    fn settle_waiters(&mut self) {
        let answer = match &self.state {
            LockState::Unlocked => Ok(self.store.clone()),
            LockState::Refused(UnlockFailure::Dismissed) => Err(StoreError::Dismissed),
            LockState::Refused(UnlockFailure::Failed(why)) => Err(StoreError::Failed(why.clone())),
            LockState::Unavailable(why) => Err(StoreError::Unavailable(why.clone())),
            LockState::Locked | LockState::Unlocking { .. } => return,
        };
        for waiter in std::mem::take(&mut self.unlock_waiters) {
            let _ = waiter.send(answer.clone());
        }
    }

    fn wait_for(&mut self, wanted: Vec<(EnvVar, SecretName)>, cx: &mut Context<Self>) -> Resolution {
        let (answer_to, answer) = oneshot::channel();
        self.next += 1;
        let id = StartId(self.next);
        let waits = self.state.waits();
        self.pending.insert(id, Pending { wanted, answer: answer_to });
        self.feed(LockEvent::StartNeeds(id), cx);
        Resolution { waits, answer }
    }

    fn workstation_locked(&mut self, cx: &mut Context<Self>) {
        let store = self.store.clone();
        cx.background_spawn(async move { store.forget() }).detach();
        self.feed(LockEvent::WorkstationLocked, cx);
    }

    /// Moves the lock by `event`, and does what the step asks.
    fn feed(&mut self, event: LockEvent, cx: &mut Context<Self>) {
        let state = std::mem::replace(&mut self.state, LockState::Locked);
        let (next, effects) = lock::step(state, event);
        self.state = next;
        for effect in effects {
            match effect {
                Effect::ShowPrompt => self.show_prompt(cx),
                Effect::Release(ids) => self.release(ids, cx),
                Effect::ReleaseWithout(ids, reason) => {
                    for id in ids {
                        if let Some(pending) = self.pending.remove(&id) {
                            let _ = pending.answer.send(plan::without(&pending.wanted, &reason));
                        }
                    }
                }
                Effect::Warn(warning) => self.warning = Some(warning),
                Effect::ClearWarning => self.warning = None,
            }
        }
        self.settle_waiters();
        cx.notify();
    }

    fn show_prompt(&mut self, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let unlock = cx.background_spawn(async move { store.unlock() });
        self.prompt = Some(cx.spawn(async move |this, cx| {
            let event = unlock_event(unlock.await);
            this.update(cx, |this, cx| {
                this.prompt = None;
                this.feed(event, cx);
            })
            .ok();
        }));
    }

    /// Looks the released starts' secrets up, each once, in the
    /// background, and answers each start.
    fn release(&mut self, ids: Vec<StartId>, cx: &mut Context<Self>) {
        let released: Vec<Pending> = ids.iter().filter_map(|id| self.pending.remove(id)).collect();
        if released.is_empty() {
            return;
        }
        let store = self.store.clone();
        let names = plan::secrets_of(released.iter().flat_map(|pending| &pending.wanted));
        cx.background_spawn(async move {
            let looked_up: BTreeMap<SecretName, Lookup> =
                names.into_iter().map(|name| (name.clone(), lookup(store.get(&name)))).collect();
            for pending in released {
                let _ = pending.answer.send(plan::resolve(&pending.wanted, &looked_up));
            }
        })
        .detach();
    }
}

/// What an unlock's outcome is to the lock.
fn unlock_event(outcome: Result<(), StoreError>) -> LockEvent {
    match outcome {
        Ok(()) => LockEvent::UnlockSucceeded,
        Err(StoreError::Dismissed) => LockEvent::UnlockFailed(UnlockFailure::Dismissed),
        Err(StoreError::Unavailable(why)) => LockEvent::NoStore(why),
        Err(error @ (StoreError::Locked | StoreError::Undecryptable | StoreError::Failed(_))) => {
            LockEvent::UnlockFailed(UnlockFailure::Failed(error.to_string()))
        }
    }
}

/// What a store read is to a start.
fn lookup(read: Result<Option<names::SecretValue>, StoreError>) -> Lookup {
    match read {
        Ok(Some(value)) => Lookup::Found(value),
        Ok(None) => Lookup::Missing,
        Err(error) => Lookup::Unreadable(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use futures::channel::mpsc::{UnboundedSender, unbounded};
    use gpui::TestAppContext;

    use super::*;
    use crate::secrets::lock::Unavailable;
    use crate::secrets::store::stand_in::{Fixture, Missing, Outcome};

    fn fixture(locked: bool, prompts: Vec<Outcome>, secrets: &[(&str, &str)]) -> Fixture {
        Fixture {
            unavailable: None,
            locked,
            prompts,
            secrets: secrets.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect(),
        }
    }

    fn installed(fixture: Fixture, cx: &mut TestAppContext) -> (Entity<Secrets>, UnboundedSender<()>) {
        let (locks, watch) = unbounded();
        let secrets = cx.update(|cx| Secrets::install(Store::stand_in(fixture), watch, cx));
        cx.run_until_parked();
        (secrets, locks)
    }

    fn wanted(pairs: &[(&str, &str)]) -> Vec<(EnvVar, SecretName)> {
        pairs.iter().map(|(var, name)| (EnvVar::parse(var).unwrap(), SecretName::parse(name).unwrap())).collect()
    }

    fn prompts(secrets: &Entity<Secrets>, cx: &mut TestAppContext) -> usize {
        secrets.read_with(cx, |secrets, _| secrets.store().as_stand_in().unwrap().prompts_shown())
    }

    /// What a start was answered, as text: each variable set with its
    /// value, and each unset one with its reason.
    type Answer = (Vec<(String, String)>, Vec<(String, UnsetReason)>);

    fn answered(answer: &mut oneshot::Receiver<Resolved>) -> Option<Answer> {
        let resolved = answer.try_recv().ok().flatten()?;
        let env = resolved.env.iter().map(|(var, value)| (var.to_string(), value.expose().to_string())).collect();
        let unset = resolved.unset.into_iter().map(|unset| (unset.var.to_string(), unset.reason)).collect();
        Some((env, unset))
    }

    /// Three starts while locked: one prompt, each waits, then each gets
    /// its value; a start after the unlock doesn't wait or prompt.
    #[gpui::test]
    fn many_starts_share_one_unlock(cx: &mut TestAppContext) {
        let (secrets, _locks) = installed(fixture(true, vec![Outcome::Accept], &[("openai", "sk-1")]), cx);
        let mut starts: Vec<Resolution> = (0..3)
            .map(|_| cx.update(|cx| Secrets::resolve(wanted(&[("OPENAI_API_KEY", "openai")]), cx)))
            .collect();
        assert!(starts.iter().all(|start| start.waits));
        cx.run_until_parked();
        assert_eq!(prompts(&secrets, cx), 1);
        for start in &mut starts {
            assert_eq!(answered(&mut start.answer), Some((vec![("OPENAI_API_KEY".into(), "sk-1".into())], Vec::new())));
        }
        assert_eq!(secrets.read_with(cx, |s, _| s.state().clone()), LockState::Unlocked);
        let mut later = cx.update(|cx| Secrets::resolve(wanted(&[("OPENAI_API_KEY", "openai")]), cx));
        assert!(!later.waits);
        cx.run_until_parked();
        assert_eq!(prompts(&secrets, cx), 1);
        assert!(answered(&mut later.answer).is_some());
    }

    /// A dismissed prompt starts the waiting starts without their secrets
    /// and warns with Unlock; a later start goes without at once; the
    /// warning's Unlock prompts again and clears it.
    #[gpui::test]
    fn a_dismissal_starts_without_and_unlock_afterwards_clears_the_warning(cx: &mut TestAppContext) {
        let (secrets, _locks) =
            installed(fixture(true, vec![Outcome::Dismiss, Outcome::Accept], &[("openai", "sk-1")]), cx);
        let mut start = cx.update(|cx| Secrets::resolve(wanted(&[("OPENAI_API_KEY", "openai")]), cx));
        cx.run_until_parked();
        assert_eq!(answered(&mut start.answer), Some((Vec::new(), vec![("OPENAI_API_KEY".into(), UnsetReason::Locked)])));
        let warning = secrets.read_with(cx, |s, _| s.warning().cloned());
        assert_eq!(warning, Some(WindowWarning::Locked(UnlockFailure::Dismissed)));
        assert!(secrets.read_with(cx, |s, _| s.offers_unlock()));
        let mut later = cx.update(|cx| Secrets::resolve(wanted(&[("OPENAI_API_KEY", "openai")]), cx));
        assert!(!later.waits);
        cx.run_until_parked();
        assert_eq!(answered(&mut later.answer).map(|(env, _)| env), Some(Vec::new()));
        assert_eq!(prompts(&secrets, cx), 1, "no prompt for a start after a dismissal");
        cx.update(Secrets::ask_unlock);
        assert!(!secrets.read_with(cx, |s, _| s.offers_unlock()), "not while the prompt shows");
        cx.run_until_parked();
        assert_eq!(prompts(&secrets, cx), 2);
        assert_eq!(secrets.read_with(cx, |s, _| s.warning().cloned()), None);
        assert!(!secrets.read_with(cx, |s, _| s.offers_unlock()));
    }

    /// No store: a start goes without at once, and the warning names why
    /// and offers no Unlock.
    #[gpui::test]
    fn no_store_starts_without_and_warns_without_unlock(cx: &mut TestAppContext) {
        let mut missing = fixture(true, Vec::new(), &[]);
        missing.unavailable = Some(Missing::NoSecretService);
        let (secrets, _locks) = installed(missing, cx);
        assert_eq!(secrets.read_with(cx, |s, _| s.warning().cloned()), None, "no warning until a start needs one");
        let mut start = cx.update(|cx| Secrets::resolve(wanted(&[("GITHUB_TOKEN", "github")]), cx));
        assert!(!start.waits);
        let reason = UnsetReason::Unavailable(Unavailable::NoSecretService);
        assert_eq!(answered(&mut start.answer), Some((Vec::new(), vec![("GITHUB_TOKEN".into(), reason)])));
        let warning = secrets.read_with(cx, |s, _| s.warning().cloned());
        assert_eq!(warning, Some(WindowWarning::Unavailable(Unavailable::NoSecretService)));
        assert!(!warning.unwrap().offers_unlock());
        assert!(!secrets.read_with(cx, |s, _| s.offers_unlock()));
        assert_eq!(prompts(&secrets, cx), 0);
    }

    /// A missing secret leaves its variable unset with no warning.
    #[gpui::test]
    fn a_missing_secret_is_unset_without_a_warning(cx: &mut TestAppContext) {
        let (secrets, _locks) = installed(fixture(false, Vec::new(), &[("openai", "sk-1")]), cx);
        let mut start = cx.update(|cx| Secrets::resolve(wanted(&[("A", "openai"), ("B", "gone")]), cx));
        cx.run_until_parked();
        assert_eq!(
            answered(&mut start.answer),
            Some((vec![("A".into(), "sk-1".into())], vec![("B".into(), UnsetReason::NotInStore)]))
        );
        assert_eq!(secrets.read_with(cx, |s, _| s.warning().cloned()), None);
    }

    /// A workstation lock relocks: the next start waits for a new prompt.
    #[gpui::test]
    fn a_workstation_lock_asks_again(cx: &mut TestAppContext) {
        let (secrets, locks) = installed(fixture(true, vec![Outcome::Accept], &[("openai", "sk-1")]), cx);
        let mut first = cx.update(|cx| Secrets::resolve(wanted(&[("K", "openai")]), cx));
        cx.run_until_parked();
        assert!(answered(&mut first.answer).is_some());
        locks.unbounded_send(()).unwrap();
        cx.run_until_parked();
        assert_eq!(secrets.read_with(cx, |s, _| s.state().clone()), LockState::Locked);
        let mut second = cx.update(|cx| Secrets::resolve(wanted(&[("K", "openai")]), cx));
        assert!(second.waits);
        cx.run_until_parked();
        assert_eq!(prompts(&secrets, cx), 2);
        assert_eq!(answered(&mut second.answer).map(|(env, _)| env), Some(vec![("K".into(), "sk-1".into())]));
        // The debug action does the same, on the stand-in.
        cx.update(Secrets::simulate_workstation_lock);
        assert_eq!(secrets.read_with(cx, |s, _| s.state().clone()), LockState::Locked);
    }

    /// The settings' unlock wait: it prompts once, gets the store when the
    /// prompt is accepted, shares a prompt with a waiting start, answers
    /// at once when open already, and says why when refused or when there is
    /// no store.
    #[gpui::test]
    fn the_settings_wait_for_the_unlock_and_get_the_store(cx: &mut TestAppContext) {
        let (secrets, _locks) =
            installed(fixture(true, vec![Outcome::Dismiss, Outcome::Accept], &[("openai", "sk-1")]), cx);
        let mut refused = cx.update(Secrets::unlocked);
        cx.run_until_parked();
        assert!(matches!(refused.try_recv(), Ok(Some(Err(StoreError::Dismissed)))));
        let mut start = cx.update(|cx| Secrets::resolve(wanted(&[("K", "openai")]), cx));
        assert!(!start.waits, "refused: a start goes without");
        let mut accepted = cx.update(Secrets::unlocked);
        let mut also = cx.update(Secrets::unlocked);
        cx.run_until_parked();
        assert_eq!(prompts(&secrets, cx), 2, "one prompt for both waits");
        for wait in [&mut accepted, &mut also] {
            let store = wait.try_recv().ok().flatten().expect("answered").expect("the store");
            assert_eq!(store.list().unwrap().len(), 1);
        }
        assert!(answered(&mut start.answer).is_some());
        let mut open = cx.update(Secrets::unlocked);
        assert!(matches!(open.try_recv(), Ok(Some(Ok(_)))), "open already: at once");
        assert_eq!(prompts(&secrets, cx), 2);
        // No store.
        let mut missing = fixture(true, Vec::new(), &[]);
        missing.unavailable = Some(Missing::NoSecretService);
        let (_secrets, _locks) = installed(missing, cx);
        let mut none = cx.update(Secrets::unlocked);
        cx.run_until_parked();
        assert!(matches!(none.try_recv(), Ok(Some(Err(StoreError::Unavailable(Unavailable::NoSecretService))))));
    }

    /// Without installed secrets a start goes without at once.
    #[gpui::test]
    fn without_secrets_installed_a_start_goes_without(cx: &mut TestAppContext) {
        let mut start = cx.update(|cx| Secrets::resolve(wanted(&[("K", "openai")]), cx));
        assert!(!start.waits);
        assert_eq!(answered(&mut start.answer).map(|(env, unset)| (env.len(), unset.len())), Some((0, 1)));
    }
}
