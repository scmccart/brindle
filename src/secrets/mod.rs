//! Environment secrets (OpenSpec changes `env-secrets` and
//! `secrets-unlock-on-request`): a config entry names a secret kept in the
//! operating system's store, and a start looks its value up and passes it
//! to the program's environment, never writing it to the config, the
//! session file, a log or a checkpoint. A start reads the store without a
//! prompt; only the person's Unlock asks for one.
//!
//! - [`names`]: secret and variable names, parsed at the boundary, and the
//!   wiped value type.
//! - [`plan`]: which variables a start wants from the store, and how the
//!   answers fill them (pure).
//! - [`lock`]: the lock state machine the unlock prompt follows (pure).
//! - [`notices`]: the words of the tab lines and the window warning (pure).
//! - [`store`]: the store seam (Secret Service, Windows Hello and
//!   Credential Manager, or a test stand-in).
//! - [`session_lock`]: the workstation-lock seam.
//! - [`cli`]: `brindle secret`.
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

use cli::SecretRequest;
use lock::{Effect, LockEvent, LockState, Read, ReadFound, ReadPlan, WindowWarning, WriteRoute};
use names::{EnvVar, SecretName};
use plan::{Gate, Lookup, Resolved, UnsetReason, WaitReason};
use store::{Cancel, Canceller, Store, StoreError};

/// The instance's secrets: the one lock every window shares ([`lock`]) and
/// the store. Store calls run on the background executor (`process R13`);
/// what to do next is [`lock::step`]'s.
pub struct Secrets {
    state: LockState,
    store: Store,
    warning: Option<WindowWarning>,
    /// The unlock prompt, while one shows.
    prompt: Option<Prompt>,
    /// How many prompts this run asked for: which one an outcome is from.
    prompts: u64,
    /// The first secret's Save, waiting for the unlock it asked for
    /// ([`Secrets::unlocked`]).
    unlock_waiters: Vec<oneshot::Sender<Result<Store, StoreError>>>,
    /// The last workstation lock's `forget`, until the next unlock has
    /// waited for it: forget and unlock run in the order they were asked,
    /// so an unlock never returns the key a lock is about to wipe.
    forgetting: Option<Task<()>>,
    /// A check without a prompt ([`lock::Effect::Check`]), while one runs;
    /// the first check at install too.
    checking: Option<Task<()>>,
    /// The starts held until the store can give their secrets
    /// ([`plan::gate`]): answered, all at once, when an unlock settles.
    waiting: Vec<Waiting>,
    /// How many starts were asked for: the next one's [`StartId`].
    started: u64,
    /// The read that answers the waiting starts after an unlock, while one
    /// runs: new waiters stay in `waiting` until it ends.
    releasing: Option<Task<()>>,
    /// The saved "holds a Brindle secret" flag, read in the background
    /// (it is a file), for [`plan::gate`].
    flag: Option<bool>,
    /// How many times the lock moved: a release that ends with the lock
    /// where it began has nothing new to retry on ([`Self::settle_starts`]).
    moves: u64,
    _watch: Task<()>,
}

/// Which start asked for its secrets: what its zone asks
/// [`Secrets::waiting_for`] about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartId(u64);

/// A start held for its secrets, and the answer it waits for. A zone
/// that is closed has dropped the receiver, so the answer starts nothing.
struct Waiting {
    id: StartId,
    wanted: Vec<(EnvVar, SecretName)>,
    send: oneshot::Sender<Resolved>,
    /// Whether the start waits for an unlock. A limit reader's doesn't: it
    /// is dropped instead, its receiver cancelled, and the reader skips
    /// the read ([`Secrets::start_unheld`]).
    patient: bool,
}

/// What a waiting start tells its zone: the variables it waits for, and
/// why, as the lock stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingFor {
    pub vars: Vec<EnvVar>,
    pub reason: WaitReason,
}

/// The prompt that shows: its task, which feeds its outcome, the number it
/// was asked as, and what cancels it.
struct Prompt {
    _task: Task<()>,
    number: u64,
    canceller: Canceller,
}

/// The installed [`Secrets`].
struct Installed(Entity<Secrets>);

impl Global for Installed {}

impl Secrets {
    /// Makes the instance's secrets over `store`, checks in the background
    /// whether the store is there (asking the bus only on Linux), and
    /// relocks at each item of `locks` (the workstation's locks,
    /// [`session_lock::watch`]). Whether the store holds a Brindle secret
    /// is asked when the lock is first needed: a start's read, the
    /// Secrets section, an Unlock.
    pub fn install(store: Store, locks: UnboundedReceiver<()>, cx: &mut App) -> Entity<Self> {
        let entity = cx.new(|cx: &mut Context<Self>| {
            let watch = cx.spawn(async move |this, cx| {
                let mut locks = locks;
                while locks.next().await.is_some() {
                    if this.update(cx, |this, cx| this.workstation_locked(cx)).is_err() {
                        break;
                    }
                }
            });
            let found = {
                let store = store.clone();
                cx.background_spawn(async move { store.available() })
            };
            let checking = cx.spawn(async move |this, cx| {
                let found = found.await;
                this.update(cx, |this, cx| {
                    this.checking = None;
                    if let Err(why) = found {
                        this.feed(LockEvent::NoStore(why), cx);
                    }
                })
                .ok();
            });
            Self {
                state: LockState::START,
                store,
                warning: None,
                prompt: None,
                prompts: 0,
                unlock_waiters: Vec::new(),
                forgetting: None,
                checking: Some(checking),
                waiting: Vec::new(),
                started: 0,
                releasing: None,
                flag: None,
                moves: 0,
                _watch: watch,
            }
        });
        entity.update(cx, |secrets, cx| secrets.refresh_flag(cx));
        cx.set_global(Installed(entity.clone()));
        entity
    }

    /// The installed secrets, if any.
    pub fn global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<Installed>().map(|installed| installed.0.clone())
    }

    /// Resolves `wanted` for a start, from the store without a prompt: a
    /// start, a restore, a reconnect, an agent or a limit read. While the
    /// store is locked and holds a Brindle secret, or is missing for a
    /// reason that can pass while one is held, the start waits for the
    /// person's Unlock ([`plan::gate`]), and its answer comes once the
    /// store gives the secrets; the [`StartId`] says which start it is.
    /// Without installed secrets (a unit test's app) the start goes without
    /// them.
    pub fn start(wanted: Vec<(EnvVar, SecretName)>, cx: &mut App) -> (StartId, oneshot::Receiver<Resolved>) {
        Self::start_as(wanted, true, cx)
    }

    /// [`Self::start`] for a limit reader, which never waits for an unlock
    /// (`secrets` "Limit reads never ask for an unlock"): a start the store
    /// would hold is dropped, so its receiver is cancelled and the reader
    /// is skipped until its next trigger.
    pub fn start_unheld(wanted: Vec<(EnvVar, SecretName)>, cx: &mut App) -> (StartId, oneshot::Receiver<Resolved>) {
        Self::start_as(wanted, false, cx)
    }

    fn start_as(wanted: Vec<(EnvVar, SecretName)>, patient: bool, cx: &mut App) -> (StartId, oneshot::Receiver<Resolved>) {
        match Self::global(cx) {
            Some(secrets) => secrets.update(cx, |secrets, cx| secrets.begin(wanted, patient, cx)),
            None => {
                let (send, answer) = oneshot::channel();
                let reason = UnsetReason::Unavailable(lock::Unavailable::Unsupported);
                let _ = send.send(plan::without(&wanted, &reason));
                (StartId(0), answer)
            }
        }
    }

    /// [`Self::start`], for a caller that needs no id.
    #[cfg(test)]
    pub fn resolve(wanted: Vec<(EnvVar, SecretName)>, cx: &mut App) -> oneshot::Receiver<Resolved> {
        Self::start(wanted, cx).1
    }

    /// What the start `id` waits for, while it waits: its variables, and
    /// why, as the lock stands now. `None` once it is answered.
    pub fn waiting_for(&self, id: StartId) -> Option<WaitingFor> {
        let waiting = self.waiting.iter().find(|waiting| waiting.id == id)?;
        let reason = match plan::gate(&self.state, true, self.flag) {
            Gate::Wait(reason) => reason,
            // Between a change of the lock and the read it starts.
            Gate::Read | Gate::Without(_) => WaitReason::Unlocking,
        };
        let mut vars: Vec<EnvVar> = waiting.wanted.iter().map(|(var, _)| var.clone()).collect();
        vars.dedup();
        Some(WaitingFor { vars, reason })
    }

    /// What a start that wants secrets would do now ([`plan::gate`]), for a
    /// limit reader that skips rather than waits. Without installed
    /// secrets nothing waits.
    pub fn gate_now(cx: &App) -> Gate {
        match Self::global(cx) {
            Some(secrets) => {
                let secrets = secrets.read(cx);
                plan::gate(&secrets.state, true, secrets.flag)
            }
            None => Gate::Read,
        }
    }

    /// How many starts wait.
    #[cfg(test)]
    pub fn waiting_len(&self) -> usize {
        self.waiting.iter().filter(|waiting| !waiting.send.is_canceled()).count()
    }

    /// Asks for the unlock: the warning's Unlock, the palette's Unlock
    /// Secrets and the Secrets section's Unlock. The only way a prompt
    /// shows, but for the first secret's Save ([`Self::unlocked`]).
    pub fn ask_unlock(cx: &mut App) {
        if let Some(secrets) = Self::global(cx) {
            secrets.update(cx, |secrets, cx| secrets.feed(LockEvent::UnlockAsked, cx));
        }
    }

    /// Checks again, without a prompt, whether the store is there and holds
    /// a Brindle secret: the settings' Secrets section opening, and after
    /// a secret was set or deleted.
    pub fn ask_recheck(cx: &mut App) {
        if let Some(secrets) = Self::global(cx) {
            secrets.update(cx, |secrets, cx| secrets.feed(LockEvent::RecheckAsked, cx));
        }
    }

    /// A settings write ended with `outcome` ([`lock::after_write`]): one
    /// that found the store locked while the lock said it was open locks it
    /// again, and either way a check (no prompt) then says whether the
    /// store holds a Brindle secret, and so whether Unlock is offered.
    pub fn written<T>(outcome: &Result<T, StoreError>, cx: &mut App) {
        let events = lock::after_write(outcome);
        if let Some(secrets) = Self::global(cx) {
            secrets.update(cx, |secrets, cx| {
                for event in events {
                    secrets.feed(event, cx);
                }
            });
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

    /// The store, for a settings write ([`lock::write_route`]): at once
    /// while it is open; after the unlock this asks for when the locked
    /// store holds no Brindle secret yet (the first secret's Save, the one
    /// write that prompts); and otherwise why not, with no prompt. Without
    /// installed secrets there is no store.
    pub fn unlocked(cx: &mut App) -> oneshot::Receiver<Result<Store, StoreError>> {
        match Self::global(cx) {
            Some(secrets) => secrets.update(cx, |secrets, cx| secrets.for_write(cx)),
            None => {
                let (send, answer) = oneshot::channel();
                let _ = send.send(Err(StoreError::Unavailable(lock::Unavailable::Unsupported)));
                answer
            }
        }
    }

    /// The store while it is open, for a write that never asks for the
    /// unlock (the settings' Delete): else why not ([`lock::carries_out`]).
    pub fn open(cx: &App) -> Result<Store, StoreError> {
        let secrets = Self::global(cx).ok_or(StoreError::Unavailable(lock::Unavailable::Unsupported))?;
        let secrets = secrets.read(cx);
        lock::carries_out(&secrets.state).map(|()| secrets.store.clone())
    }

    /// Carries out `request` from another process (`brindle secret set` or
    /// `rm`), only while the secrets are unlocked and never with a prompt
    /// ([`lock::carries_out`]), on the background executor; then checks
    /// again whether the store holds a Brindle secret. Without installed
    /// secrets there is no store.
    pub fn carry_out(request: SecretRequest, cx: &mut App) -> oneshot::Receiver<Result<(), StoreError>> {
        match Self::global(cx) {
            Some(secrets) => secrets.update(cx, |secrets, cx| secrets.apply(request, cx)),
            None => {
                let (send, answer) = oneshot::channel();
                let _ = send.send(Err(StoreError::Unavailable(lock::Unavailable::Unsupported)));
                answer
            }
        }
    }

    /// Lists the store's names for `brindle secret list` from another
    /// process, where a locked store isn't listed (Linux, review S5): only
    /// while the secrets are unlocked, never with a prompt and never by
    /// searching a locked store, on the background executor. A store its
    /// provider locked meanwhile answers locked, and locks the lock again
    /// ([`lock::after_write`]). Without installed secrets there is no store.
    pub fn list_for_request(cx: &mut App) -> oneshot::Receiver<Result<Vec<SecretName>, StoreError>> {
        match Self::global(cx) {
            Some(secrets) => secrets.update(cx, |secrets, cx| secrets.list_open(cx)),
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

    /// Whether Unlock Secrets is offered: locked with a Brindle secret in
    /// the store and no prompt showing, or no store for a reason that can
    /// pass.
    pub fn offers_unlock(&self) -> bool {
        self.state.offers_unlock()
    }

    /// The store: what the settings' Secrets section lists, off the UI
    /// thread.
    pub fn store(&self) -> &Store {
        &self.store
    }

    fn for_write(&mut self, cx: &mut Context<Self>) -> oneshot::Receiver<Result<Store, StoreError>> {
        let (send, answer) = oneshot::channel();
        match lock::write_route(&self.state) {
            WriteRoute::Write => {
                let _ = send.send(Ok(self.store.clone()));
            }
            WriteRoute::UnlockFirst => {
                self.unlock_waiters.push(send);
                self.feed(LockEvent::FirstSecretAsked, cx);
            }
            WriteRoute::Refuse(error) => {
                let _ = send.send(Err(error));
            }
        }
        answer
    }

    fn apply(&mut self, request: SecretRequest, cx: &mut Context<Self>) -> oneshot::Receiver<Result<(), StoreError>> {
        let (send, answer) = oneshot::channel();
        if let Err(error) = lock::carries_out(&self.state) {
            let _ = send.send(Err(error));
            return answer;
        }
        let store = self.store.clone();
        let writing = cx.background_spawn(async move { request.apply(&store) });
        cx.spawn(async move |this, cx| {
            let written = writing.await;
            let events = lock::after_write(&written);
            this.update(cx, |this, cx| {
                for event in events {
                    this.feed(event, cx);
                }
            })
            .ok();
            let _ = send.send(written);
        })
        .detach();
        answer
    }

    fn list_open(&mut self, cx: &mut Context<Self>) -> oneshot::Receiver<Result<Vec<SecretName>, StoreError>> {
        let (send, answer) = oneshot::channel();
        if let Err(error) = lock::carries_out(&self.state) {
            let _ = send.send(Err(error));
            return answer;
        }
        let store = self.store.clone();
        let listing = cx.background_spawn(async move { store.list() });
        cx.spawn(async move |this, cx| {
            let listed = listing.await;
            if matches!(listed, Err(StoreError::Locked)) {
                let events = lock::after_write(&listed);
                this.update(cx, |this, cx| {
                    for event in events {
                        this.feed(event, cx);
                    }
                })
                .ok();
            }
            let _ = send.send(listed);
        })
        .detach();
        answer
    }

    /// Answers the waiters for the unlock once the lock has settled after
    /// `event`: the store when it is open, why it isn't otherwise.
    fn settle_waiters(&mut self, event: &LockEvent) {
        if self.unlock_waiters.is_empty() {
            return;
        }
        let Some(answer) = lock::waiter_answer(&self.state, event) else { return };
        let answer = answer.map(|()| self.store.clone());
        for waiter in std::mem::take(&mut self.unlock_waiters) {
            let _ = waiter.send(answer.clone());
        }
    }

    /// The workstation locked: a prompt that shows is cancelled first, then
    /// what the unlock gave is forgotten, after any forget still running,
    /// before any later unlock ([`Self::show_prompt`] waits for it). The
    /// cancel fires before the forget can run, and the store keeps nothing
    /// an unlock gains after a forget ([`store::key_slot`]), so no key
    /// outlives the lock.
    fn workstation_locked(&mut self, cx: &mut Context<Self>) {
        self.feed(LockEvent::WorkstationLocked, cx);
        let store = self.store.clone();
        let before = self.forgetting.take();
        self.forgetting = Some(cx.background_spawn(async move {
            if let Some(before) = before {
                before.await;
            }
            store.forget();
        }));
    }

    /// Checks in the background, without a prompt, whether the store is
    /// there, open, and holding a Brindle secret, and feeds what it found.
    /// A locked store that can't be listed without risking a prompt is
    /// read through the saved flag, and with none, through whether the
    /// config maps any secret (review S5, [`lock::held_of`]).
    fn check(&mut self, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let config_maps = cx.try_global::<crate::settings::Settings>().is_some_and(|settings| settings.config.maps_secrets());
        let check = cx.background_spawn(async move {
            lock::check_events(store.available(), config_maps, || {
                Ok(lock::Found { open: store.is_open()?, seen: store.look()? })
            })
        });
        self.checking = Some(cx.spawn(async move |this, cx| {
            let events = check.await;
            this.update(cx, |this, cx| {
                this.checking = None;
                for event in events {
                    this.feed(event, cx);
                }
                this.refresh_flag(cx);
            })
            .ok();
        }));
    }

    /// Starts `wanted`: held while the gate says wait, else read now.
    fn begin(
        &mut self,
        wanted: Vec<(EnvVar, SecretName)>,
        patient: bool,
        cx: &mut Context<Self>,
    ) -> (StartId, oneshot::Receiver<Resolved>) {
        let (send, answer) = oneshot::channel();
        self.started += 1;
        let id = StartId(self.started);
        let start = Waiting { id, wanted, send, patient };
        match plan::gate(&self.state, !start.wanted.is_empty(), self.flag) {
            // A start that doesn't wait is let go: its receiver is cancelled.
            Gate::Wait(_) if !patient => {}
            Gate::Wait(reason) => {
                self.waiting.push(start);
                // A start that needs a store that isn't there says so in the
                // window's warning, as a read that found none does. A wait
                // for a store that isn't there, or is locked, is also the
                // start the spec says checks again: the check shows no
                // prompt, and finds a provider that came up since, or a
                // collection the workstation's lock left open.
                match reason {
                    WaitReason::Unavailable(why) => {
                        self.feed(LockEvent::Read(ReadFound::NoStore(why)), cx);
                        self.feed(LockEvent::RecheckAsked, cx);
                    }
                    WaitReason::Locked => self.feed(LockEvent::RecheckAsked, cx),
                    // The prompt or check under way answers.
                    WaitReason::Unlocking => {}
                }
                cx.notify();
            }
            Gate::Read | Gate::Without(_) => self.read(start, cx),
        }
        (id, answer)
    }

    /// A start's read, without a prompt ([`lock::read_plan`]): its answer,
    /// and what the read found fed to the lock. A read that found the
    /// store locked, or gone for a reason that can pass while a secret is
    /// held, leaves the start waiting ([`plan::held_back`]).
    fn read(&mut self, start: Waiting, cx: &mut Context<Self>) {
        let check_first = match lock::read_plan(&self.state) {
            ReadPlan::Without(why) => {
                let _ = start.send.send(plan::without(&start.wanted, &UnsetReason::Unavailable(why.clone())));
                self.feed(LockEvent::Read(ReadFound::NoStore(why)), cx);
                return;
            }
            ReadPlan::Read => false,
            ReadPlan::CheckFirst => true,
        };
        let store = self.store.clone();
        let names = plan::secrets_of(&start.wanted);
        let reading = cx.background_spawn(async move { read_store(&store, names, check_first) });
        cx.spawn(async move |this, cx| {
            let read = reading.await;
            let mut start = Some(start);
            this.update(cx, |this, cx| {
                let Some(start) = start.take() else { return };
                let (resolved, events) = lock::after_read(&start.wanted, read);
                for event in events {
                    this.feed(event, cx);
                }
                this.settle(start, resolved, cx);
                this.refresh_flag(cx);
            })
            .ok();
            // The entity is gone: the start goes with what the read gave.
            if let Some(start) = start {
                let (resolved, _) = lock::after_read(&start.wanted, Read::NoStore(lock::Unavailable::Unsupported));
                let _ = start.send.send(resolved);
            }
        })
        .detach();
    }

    /// Answers `start` with `resolved`, unless the read leaves it waiting.
    fn settle(&mut self, start: Waiting, resolved: Resolved, cx: &mut Context<Self>) {
        if start.send.is_canceled() {
            return;
        }
        match plan::held_back(&resolved, self.flag) {
            // A start that doesn't wait is let go, its receiver cancelled.
            Some(_) if !start.patient => {}
            Some(_) => {
                self.waiting.push(start);
                cx.notify();
            }
            None => {
                let _ = start.send.send(resolved);
            }
        }
    }

    /// Releases the waiting starts once the lock no longer says wait: one
    /// background read of every secret they name answers them all, those
    /// whose zone closed since (a dropped receiver) left out.
    fn settle_starts(&mut self, cx: &mut Context<Self>) {
        self.waiting.retain(|waiting| !waiting.send.is_canceled());
        if self.waiting.is_empty() || self.releasing.is_some() {
            return;
        }
        if matches!(plan::gate(&self.state, true, self.flag), Gate::Wait(_)) {
            return;
        }
        let waiters = std::mem::take(&mut self.waiting);
        let check_first = match lock::read_plan(&self.state) {
            ReadPlan::Without(why) => {
                for waiting in waiters {
                    let _ = waiting.send.send(plan::without(&waiting.wanted, &UnsetReason::Unavailable(why.clone())));
                }
                cx.notify();
                return;
            }
            ReadPlan::Read => false,
            ReadPlan::CheckFirst => true,
        };
        let store = self.store.clone();
        let names = plan::secrets_of(waiters.iter().flat_map(|waiting| waiting.wanted.iter()));
        let reading = cx.background_spawn(async move { read_store(&store, names, check_first) });
        let moves = self.moves;
        self.releasing = Some(cx.spawn(async move |this, cx| {
            let read = reading.await;
            this.update(cx, |this, cx| {
                let mut events: Vec<LockEvent> = Vec::new();
                for waiting in waiters {
                    if waiting.send.is_canceled() {
                        continue;
                    }
                    let (resolved, found) = lock::after_read(&waiting.wanted, read.clone());
                    for event in found {
                        if !events.contains(&event) {
                            events.push(event);
                        }
                    }
                    this.settle(waiting, resolved, cx);
                }
                this.releasing = None;
                for event in events {
                    this.feed(event, cx);
                }
                // The gate said read, and the read held starts back: with
                // the lock where the release began, reading again finds the
                // same, so they wait for the lock to move.
                if this.moves != moves {
                    this.settle_starts(cx);
                }
                this.refresh_flag(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Reads the saved flag in the background (it is a file).
    fn refresh_flag(&mut self, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let reading = cx.background_spawn(async move { store.saved_flag() });
        cx.spawn(async move |this, cx| {
            let flag = reading.await;
            this.update(cx, |this, _| this.flag = flag).ok();
        })
        .detach();
    }

    /// Moves the lock by `event`, and does what the step asks.
    fn feed(&mut self, event: LockEvent, cx: &mut Context<Self>) {
        let state = std::mem::replace(&mut self.state, LockState::START);
        let (next, effects) = lock::step(state.clone(), event.clone());
        let moved = next != state;
        self.state = next;
        self.moves += u64::from(moved);
        for effect in effects {
            match effect {
                Effect::Prompt => self.show_prompt(cx),
                Effect::CancelPrompt => {
                    // Its outcome still comes, from a prompt no longer
                    // current, and counts for nothing.
                    if let Some(prompt) = self.prompt.take() {
                        prompt.canceller.cancel();
                        prompt._task.detach();
                    }
                }
                Effect::Check => self.check(cx),
                Effect::Warn(warning) => self.warning = Some(warning),
                Effect::ClearWarning => self.warning = None,
            }
        }
        self.settle_waiters(&event);
        // Only a move of the lock can change what the gate says.
        if moved {
            self.settle_starts(cx);
        }
        cx.notify();
    }

    fn show_prompt(&mut self, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let forgetting = self.forgetting.take();
        let (canceller, cancel) = Cancel::pair();
        let unlock = cx.background_spawn(async move {
            if let Some(forgetting) = forgetting {
                forgetting.await;
            }
            store.unlock(cancel)
        });
        self.prompts += 1;
        let number = self.prompts;
        let task = cx.spawn(async move |this, cx| {
            let event = lock::unlock_event(unlock.await);
            this.update(cx, |this, cx| {
                if this.prompt.as_ref().is_some_and(|prompt| prompt.number == number) {
                    this.prompt = None;
                    this.feed(event, cx);
                }
            })
            .ok();
        });
        self.prompt = Some(Prompt { _task: task, number, canceller });
    }
}

/// A start's read of `names`, without a prompt: a check first when asked,
/// then each value, and what a look sees of whether the store holds a
/// Brindle secret when the check came first or a value found it locked.
/// Blocks: the background executor's.
fn read_store(store: &Store, names: Vec<SecretName>, check_first: bool) -> Read {
    if check_first && let Err(why) = store.available() {
        return Read::NoStore(why);
    }
    let looked_up: BTreeMap<SecretName, Lookup> =
        names.into_iter().map(|name| (name.clone(), plan::lookup(store.get_quietly(&name)))).collect();
    let holds = (check_first || plan::found_locked(&looked_up)).then(|| store.look());
    Read::Looked { looked_up, holds, checked: check_first }
}

#[cfg(test)]
mod tests {
    use futures::channel::mpsc::{UnboundedSender, unbounded};
    use gpui::TestAppContext;

    use super::*;
    use crate::secrets::lock::{Held, Unavailable, UnlockFailure};
    use crate::secrets::names::SecretValue;
    use crate::secrets::store::stand_in::{Fixture, Missing, Outcome};

    fn fixture(locked: bool, prompts: Vec<Outcome>, secrets: &[(&str, &str)]) -> Fixture {
        Fixture {
            unavailable: None,
            locked,
            prompts,
            secrets: secrets.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect(),
            ..Fixture::default()
        }
    }

    fn installed(fixture: Fixture, cx: &mut TestAppContext) -> (Entity<Secrets>, UnboundedSender<()>) {
        installed_over(Store::stand_in(fixture), cx)
    }

    fn installed_over(store: Store, cx: &mut TestAppContext) -> (Entity<Secrets>, UnboundedSender<()>) {
        let (locks, watch) = unbounded();
        let secrets = cx.update(|cx| Secrets::install(store, watch, cx));
        cx.run_until_parked();
        (secrets, locks)
    }

    /// A locked store holding `secrets` that, as the Linux store, isn't
    /// listed while locked (review S5), with the saved flag `flag`.
    fn unlisted(secrets: &[(&str, &str)], flag: Option<bool>) -> Store {
        let mut linux = fixture(true, vec![Outcome::Accept], secrets);
        linux.lists_while_locked = false;
        Store::stand_in_with(linux, store::held_flag::HeldFlag::memory(flag))
    }

    fn saved_flag(secrets: &Entity<Secrets>, cx: &mut TestAppContext) -> Option<bool> {
        secrets.read_with(cx, |secrets, _| secrets.store().saved_flag())
    }

    fn wanted(pairs: &[(&str, &str)]) -> Vec<(EnvVar, SecretName)> {
        pairs.iter().map(|(var, name)| (EnvVar::parse(var).unwrap(), SecretName::parse(name).unwrap())).collect()
    }

    fn prompts(secrets: &Entity<Secrets>, cx: &mut TestAppContext) -> usize {
        secrets.read_with(cx, |secrets, _| secrets.store().as_stand_in().unwrap().prompts_shown())
    }

    fn state(secrets: &Entity<Secrets>, cx: &mut TestAppContext) -> LockState {
        secrets.read_with(cx, |secrets, _| secrets.state().clone())
    }

    fn warning(secrets: &Entity<Secrets>, cx: &mut TestAppContext) -> Option<WindowWarning> {
        secrets.read_with(cx, |secrets, _| secrets.warning().cloned())
    }

    fn waiting(secrets: &Entity<Secrets>, cx: &mut TestAppContext) -> usize {
        secrets.read_with(cx, |secrets, _| secrets.waiting_len())
    }

    fn offers(secrets: &Entity<Secrets>, cx: &mut TestAppContext) -> bool {
        secrets.read_with(cx, |secrets, _| secrets.offers_unlock())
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

    fn resolve(pairs: &[(&str, &str)], cx: &mut TestAppContext) -> oneshot::Receiver<Resolved> {
        let wanted = wanted(pairs);
        cx.update(|cx| Secrets::resolve(wanted, cx))
    }

    const HELD: LockState = LockState::Locked { held: Held::Secrets };
    const OPEN_HELD: LockState = LockState::Unlocked { held: Held::Secrets };

    fn is_open(secrets: &Entity<Secrets>, cx: &mut TestAppContext) -> Result<bool, StoreError> {
        secrets.read_with(cx, |secrets, _| secrets.store().is_open())
    }

    /// `secrets`' "Restore with the store locked": three starts while
    /// locked never prompt; each waits, and the warning offers Unlock. The
    /// person's Unlock prompts once, answers all three with the value, and
    /// the next start gets it too.
    #[gpui::test]
    fn starts_never_prompt_and_wait_while_locked(cx: &mut TestAppContext) {
        let (secrets, _locks) = installed(fixture(true, vec![Outcome::Accept], &[("openai", "sk-1")]), cx);
        let mut starts: Vec<_> = (0..3).map(|_| resolve(&[("OPENAI_API_KEY", "openai")], cx)).collect();
        cx.run_until_parked();
        for start in &mut starts {
            assert_eq!(answered(start), None, "held, not answered");
        }
        assert_eq!(waiting(&secrets, cx), 3);
        assert_eq!(prompts(&secrets, cx), 0, "no start prompts");
        assert_eq!(state(&secrets, cx), HELD);
        assert_eq!(warning(&secrets, cx), Some(WindowWarning::Locked(None)));
        assert!(offers(&secrets, cx));
        cx.update(Secrets::ask_unlock);
        assert!(!offers(&secrets, cx), "not while the prompt shows");
        cx.run_until_parked();
        assert_eq!(prompts(&secrets, cx), 1, "one prompt for the three");
        assert_eq!(state(&secrets, cx), OPEN_HELD);
        assert_eq!(warning(&secrets, cx), None);
        for start in &mut starts {
            assert_eq!(answered(start).map(|(env, _)| env), Some(vec![("OPENAI_API_KEY".into(), "sk-1".into())]));
        }
        assert_eq!(waiting(&secrets, cx), 0);
        let mut later = resolve(&[("OPENAI_API_KEY", "openai")], cx);
        cx.run_until_parked();
        assert_eq!(answered(&mut later).map(|(env, _)| env), Some(vec![("OPENAI_API_KEY".into(), "sk-1".into())]));
        assert_eq!(prompts(&secrets, cx), 1);
    }

    /// A start asked while locked, with the gate saying wait, is held at
    /// once, and its zone is told what it waits for and why.
    #[gpui::test]
    fn a_start_while_locked_tells_its_zone_what_it_waits_for(cx: &mut TestAppContext) {
        let (secrets, _locks) = installed(fixture(true, vec![Outcome::Dismiss, Outcome::Accept], &[("openai", "sk-1")]), cx);
        let first = resolve(&[("K", "openai")], cx);
        cx.run_until_parked();
        let (id, mut held) = cx.update(|cx| Secrets::start(wanted(&[("K", "openai"), ("L", "openai")]), cx));
        let waits = |cx: &mut TestAppContext| secrets.read_with(cx, |s, _| s.waiting_for(id));
        assert_eq!(
            waits(cx),
            Some(WaitingFor {
                vars: vec![EnvVar::parse("K").unwrap(), EnvVar::parse("L").unwrap()],
                reason: WaitReason::Locked
            }),
            "held at once, with no read"
        );
        cx.update(Secrets::ask_unlock);
        assert_eq!(waits(cx).map(|w| w.reason), Some(WaitReason::Unlocking));
        cx.run_until_parked();
        // A dismissed prompt leaves it waiting, locked.
        assert_eq!(answered(&mut held), None);
        assert_eq!(waits(cx).map(|w| w.reason), Some(WaitReason::Locked));
        assert_eq!(warning(&secrets, cx), Some(WindowWarning::Locked(Some(UnlockFailure::Dismissed))));
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        assert_eq!(
            answered(&mut held).map(|(env, _)| env),
            Some(vec![("K".into(), "sk-1".into()), ("L".into(), "sk-1".into())])
        );
        assert_eq!(waits(cx), None, "answered: no longer waiting");
        drop(first);
    }

    /// A start whose zone closed while it waited (a dropped receiver)
    /// starts nothing, and doesn't hold the others.
    #[gpui::test]
    fn a_dropped_waiter_is_skipped_and_the_others_are_answered(cx: &mut TestAppContext) {
        let (secrets, _locks) = installed(fixture(true, vec![Outcome::Accept], &[("openai", "sk-1")]), cx);
        let gone = resolve(&[("K", "openai")], cx);
        let mut kept = resolve(&[("K", "openai")], cx);
        cx.run_until_parked();
        assert_eq!(waiting(&secrets, cx), 2);
        drop(gone);
        assert_eq!(waiting(&secrets, cx), 1, "a closed zone no longer counts");
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        assert_eq!(answered(&mut kept).map(|(env, _)| env), Some(vec![("K".into(), "sk-1".into())]));
        assert_eq!(waiting(&secrets, cx), 0);
    }

    /// A limit reader asks the gate and skips while a start would wait; once
    /// unlocked it reads.
    #[gpui::test]
    fn the_gate_now_says_wait_while_locked_and_read_once_unlocked(cx: &mut TestAppContext) {
        let (_secrets, _locks) = installed(fixture(true, vec![Outcome::Accept], &[("openai", "sk-1")]), cx);
        let _held = resolve(&[("K", "openai")], cx);
        cx.run_until_parked();
        assert!(cx.update(|cx| Secrets::gate_now(cx)).waits());
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        assert!(!cx.update(|cx| Secrets::gate_now(cx)).waits());
    }

    /// A workstation lock while starts wait changes nothing: they keep
    /// waiting for the next unlock.
    #[gpui::test]
    fn a_workstation_lock_leaves_the_waiting_starts_waiting(cx: &mut TestAppContext) {
        let (secrets, locks) = installed(fixture(true, vec![Outcome::Accept], &[("openai", "sk-1")]), cx);
        let mut start = resolve(&[("K", "openai")], cx);
        cx.run_until_parked();
        locks.unbounded_send(()).unwrap();
        cx.run_until_parked();
        assert_eq!((answered(&mut start), waiting(&secrets, cx)), (None, 1));
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        assert_eq!(answered(&mut start).map(|(env, _)| env), Some(vec![("K".into(), "sk-1".into())]));
    }

    /// `secrets`' "No secrets set": a locked store that holds no Brindle
    /// secret gives no warning and no Unlock, and the start's secret is
    /// simply missing.
    #[gpui::test]
    fn a_locked_store_with_no_secrets_warns_of_nothing(cx: &mut TestAppContext) {
        let (secrets, _locks) = installed(fixture(true, vec![Outcome::Accept], &[]), cx);
        let mut start = resolve(&[("OPENAI_API_KEY", "openai")], cx);
        cx.run_until_parked();
        assert_eq!(answered(&mut start), Some((Vec::new(), vec![("OPENAI_API_KEY".into(), UnsetReason::NotInStore)])));
        assert_eq!(warning(&secrets, cx), None);
        assert!(!offers(&secrets, cx));
        assert_eq!(state(&secrets, cx), LockState::Locked { held: Held::Empty });
        assert_eq!(prompts(&secrets, cx), 0);
        // The palette's action can't prompt either: nothing to unlock for.
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        assert_eq!(prompts(&secrets, cx), 0);
    }

    /// A dismissed Unlock leaves the lock locked, warns with the failure
    /// and still offers Unlock; starts keep waiting, with no prompt of their
    /// own, and the next Unlock answers them.
    #[gpui::test]
    fn a_dismissed_unlock_warns_and_starts_keep_waiting(cx: &mut TestAppContext) {
        let (secrets, _locks) =
            installed(fixture(true, vec![Outcome::Dismiss, Outcome::Accept], &[("openai", "sk-1")]), cx);
        let mut start = resolve(&[("K", "openai")], cx);
        cx.run_until_parked();
        assert_eq!(answered(&mut start), None);
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        assert_eq!(warning(&secrets, cx), Some(WindowWarning::Locked(Some(UnlockFailure::Dismissed))));
        assert!(offers(&secrets, cx));
        let mut later = resolve(&[("K", "openai")], cx);
        cx.run_until_parked();
        assert_eq!((answered(&mut start), answered(&mut later), waiting(&secrets, cx)), (None, None, 2));
        assert_eq!(prompts(&secrets, cx), 1, "no prompt for a start after a dismissal");
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        assert_eq!(answered(&mut start).map(|(env, _)| env), Some(vec![("K".into(), "sk-1".into())]));
        assert_eq!(answered(&mut later).map(|(env, _)| env), Some(vec![("K".into(), "sk-1".into())]));
    }

    /// No store on a platform that has none: a start goes without at once,
    /// and the warning names why and offers no Unlock.
    #[gpui::test]
    fn no_store_starts_without_and_warns_without_unlock(cx: &mut TestAppContext) {
        let mut missing = fixture(true, Vec::new(), &[]);
        missing.unavailable = Some(Missing::Unsupported);
        let (secrets, _locks) = installed(missing, cx);
        assert_eq!(warning(&secrets, cx), None, "no warning until a start needs one");
        let mut start = resolve(&[("GITHUB_TOKEN", "github")], cx);
        let reason = UnsetReason::Unavailable(Unavailable::Unsupported);
        assert_eq!(answered(&mut start), Some((Vec::new(), vec![("GITHUB_TOKEN".into(), reason)])));
        let shown = warning(&secrets, cx);
        assert_eq!(shown, Some(WindowWarning::Unavailable(Unavailable::Unsupported)));
        assert!(!shown.unwrap().offers_unlock());
        assert!(!offers(&secrets, cx));
        assert_eq!(prompts(&secrets, cx), 0);
    }

    /// S1: no Secret Service at launch is checked again on demand, never
    /// with a prompt. A start that wants a secret waits (a mapped secret
    /// counts as held); the section's check finds the provider once it is
    /// there, and the start stays waiting, locked; Unlock prompts and
    /// answers it.
    #[gpui::test]
    fn a_store_missing_at_launch_is_checked_again_without_a_prompt(cx: &mut TestAppContext) {
        let mut missing = fixture(true, vec![Outcome::Accept], &[("github", "ghp-1")]);
        missing.unavailable = Some(Missing::NoSecretService);
        let (secrets, _locks) = installed(missing, cx);
        assert_eq!(state(&secrets, cx), LockState::Unavailable(Unavailable::NoSecretService));
        let mut start = resolve(&[("GITHUB_TOKEN", "github")], cx);
        cx.run_until_parked();
        assert_eq!(answered(&mut start), None, "no store yet, a mapped secret held: it waits");
        assert!(offers(&secrets, cx), "a reason that can pass offers Unlock");
        assert!(secrets.read_with(cx, |s, _| s.warning().is_some_and(WindowWarning::offers_unlock)));
        // The provider starts.
        secrets.read_with(cx, |s, _| s.store().as_stand_in().unwrap().appear());
        cx.update(Secrets::ask_recheck);
        cx.run_until_parked();
        assert_eq!(state(&secrets, cx), HELD, "found, with no prompt");
        assert_eq!(warning(&secrets, cx), None);
        assert_eq!((answered(&mut start), prompts(&secrets, cx)), (None, 0), "found, still waiting, no prompt");
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        assert_eq!(prompts(&secrets, cx), 1);
        assert_eq!(state(&secrets, cx), OPEN_HELD);
        assert_eq!(answered(&mut start).map(|(env, _)| env), Some(vec![("GITHUB_TOKEN".into(), "ghp-1".into())]));
    }

    /// `secrets`' "A missing store is checked again": a start that waits on
    /// a store that isn't there checks again at its own start, with no
    /// prompt. The provider came up with its collection open since: the
    /// next start finds it, and both starts get their secret.
    #[gpui::test]
    fn a_start_waiting_on_a_missing_store_checks_again_without_a_prompt(cx: &mut TestAppContext) {
        let mut missing = fixture(false, vec![Outcome::Accept], &[("github", "ghp-1")]);
        missing.unavailable = Some(Missing::NoSecretService);
        let (secrets, _locks) = installed(missing, cx);
        let mut first = resolve(&[("GITHUB_TOKEN", "github")], cx);
        cx.run_until_parked();
        assert_eq!((answered(&mut first), waiting(&secrets, cx)), (None, 1), "no store yet: it waits");
        assert_eq!(state(&secrets, cx), LockState::Unavailable(Unavailable::NoSecretService));
        secrets.read_with(cx, |s, _| s.store().as_stand_in().unwrap().appear());
        let mut next = resolve(&[("GITHUB_TOKEN", "github")], cx);
        cx.run_until_parked();
        let token = Some(vec![("GITHUB_TOKEN".into(), "ghp-1".into())]);
        assert_eq!(answered(&mut first).map(|(env, _)| env), token);
        assert_eq!(answered(&mut next).map(|(env, _)| env), token);
        assert_eq!(waiting(&secrets, cx), 0);
        assert_eq!(warning(&secrets, cx), None);
        assert_eq!(prompts(&secrets, cx), 0, "found without a prompt");
    }

    /// `secrets`' "Workstation lock on Linux with the collection still
    /// open": the lock leaves the collection open (nothing to forget), so
    /// the next start's check finds it open and the tab starts with its
    /// secret, with no second prompt.
    #[gpui::test]
    fn a_collection_left_open_by_the_workstation_lock_is_found_without_a_prompt(cx: &mut TestAppContext) {
        let (secrets, locks) = installed(fixture(true, vec![Outcome::Accept], &[("openai", "sk-1")]), cx);
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        assert_eq!((state(&secrets, cx), prompts(&secrets, cx)), (OPEN_HELD, 1));
        secrets.read_with(cx, |s, _| s.store().as_stand_in().unwrap().keep_open_through_forget());
        locks.unbounded_send(()).unwrap();
        cx.run_until_parked();
        assert_eq!(state(&secrets, cx), HELD, "Brindle's lock follows the workstation's");
        assert_eq!(is_open(&secrets, cx), Ok(true), "the collection stayed open");
        let mut start = resolve(&[("K", "openai")], cx);
        cx.run_until_parked();
        assert_eq!(answered(&mut start).map(|(env, _)| env), Some(vec![("K".into(), "sk-1".into())]));
        assert_eq!(state(&secrets, cx), OPEN_HELD);
        assert_eq!(warning(&secrets, cx), None);
        assert_eq!(prompts(&secrets, cx), 1, "no prompt for the start");
    }

    /// `process R13`: a read the gate lets through and the lock holds back
    /// (the store locked, holding a secret, while the saved flag says none
    /// and a check is still under way) waits for the lock to move; it
    /// doesn't read again in a loop.
    #[gpui::test]
    fn a_start_held_back_by_its_read_waits_for_the_lock_instead_of_reading_again(cx: &mut TestAppContext) {
        let mut missing = fixture(true, vec![Outcome::Dismiss], &[("openai", "sk-1")]);
        missing.unavailable = Some(Missing::NoSecretService);
        let (secrets, _locks) =
            installed_over(Store::stand_in_with(missing, store::held_flag::HeldFlag::memory(Some(false))), cx);
        secrets.read_with(cx, |s, _| s.store().as_stand_in().unwrap().appear());
        let mut start = resolve(&[("K", "openai")], cx);
        cx.update(Secrets::ask_unlock);
        assert_eq!(state(&secrets, cx), LockState::Finding(Unavailable::NoSecretService));
        cx.run_until_parked();
        assert_eq!(answered(&mut start), None);
        assert_eq!(waiting(&secrets, cx), 1);
        let reads = secrets.read_with(cx, |s, _| s.store().as_stand_in().unwrap().quiet_reads());
        assert_eq!(reads, 1, "one read of the one secret");
    }

    /// Unlock while the store wasn't there checks first: a store found
    /// holding a secret is unlocked; one found holding none isn't.
    #[gpui::test]
    fn unlock_with_no_store_checks_and_prompts_only_for_held_secrets(cx: &mut TestAppContext) {
        for (held, prompted) in [(&[("github", "ghp-1")][..], 1), (&[][..], 0)] {
            let mut missing = fixture(true, vec![Outcome::Accept], held);
            missing.unavailable = Some(Missing::NoSecretService);
            let (secrets, _locks) = installed(missing, cx);
            secrets.read_with(cx, |s, _| s.store().as_stand_in().unwrap().appear());
            cx.update(Secrets::ask_unlock);
            assert_eq!(state(&secrets, cx), LockState::Finding(Unavailable::NoSecretService));
            cx.run_until_parked();
            assert_eq!(prompts(&secrets, cx), prompted);
            let expected =
                if prompted == 1 { OPEN_HELD } else { LockState::Locked { held: Held::Empty } };
            assert_eq!(state(&secrets, cx), expected);
        }
    }

    /// B1: the store locks itself while Brindle's lock says open (a
    /// provider's idle lock, a locker that bypasses logind). The next start
    /// finds it locked and waits, with no prompt; the lock is locked
    /// again and offers Unlock.
    #[gpui::test]
    fn a_store_that_locks_itself_is_read_without_a_prompt(cx: &mut TestAppContext) {
        let (secrets, _locks) = installed(fixture(false, Vec::new(), &[("openai", "sk-1")]), cx);
        let mut first = resolve(&[("K", "openai")], cx);
        cx.run_until_parked();
        assert_eq!(answered(&mut first).map(|(env, _)| env.len()), Some(1));
        assert_eq!(state(&secrets, cx), LockState::Unlocked { held: Held::Unknown }, "open at login, found by a read");
        secrets.read_with(cx, |s, _| s.store().as_stand_in().unwrap().relock());
        let mut start = resolve(&[("K", "openai")], cx);
        cx.run_until_parked();
        assert_eq!((answered(&mut start), waiting(&secrets, cx)), (None, 1), "found locked: it waits");
        assert_eq!(state(&secrets, cx), HELD);
        assert_eq!(warning(&secrets, cx), Some(WindowWarning::Locked(None)));
        assert_eq!(prompts(&secrets, cx), 0);
        // The settings find it locked too: locked, and Unlock works.
        cx.update(|cx| Secrets::written(&Err::<(), _>(StoreError::Locked), cx));
        cx.run_until_parked();
        assert!(offers(&secrets, cx));
        assert!(matches!(cx.update(|cx| Secrets::open(cx)), Err(StoreError::Locked)));
    }

    /// A missing secret leaves its variable unset with no warning.
    #[gpui::test]
    fn a_missing_secret_is_unset_without_a_warning(cx: &mut TestAppContext) {
        let (secrets, _locks) = installed(fixture(false, Vec::new(), &[("openai", "sk-1")]), cx);
        let mut start = resolve(&[("A", "openai"), ("B", "gone")], cx);
        cx.run_until_parked();
        assert_eq!(
            answered(&mut start),
            Some((vec![("A".into(), "sk-1".into())], vec![("B".into(), UnsetReason::NotInStore)]))
        );
        assert_eq!(warning(&secrets, cx), None);
    }

    /// A workstation lock relocks: the store keeps nothing the unlock gave,
    /// and the next start (an agent's restart reads the same way) waits,
    /// with no prompt.
    #[gpui::test]
    fn a_workstation_lock_relocks_without_a_prompt(cx: &mut TestAppContext) {
        let (secrets, locks) = installed(fixture(true, vec![Outcome::Accept], &[("openai", "sk-1")]), cx);
        // Before the check, Unlock checks and prompts nothing.
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        assert_eq!((state(&secrets, cx), prompts(&secrets, cx)), (HELD, 0));
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        assert_eq!(state(&secrets, cx), OPEN_HELD);
        locks.unbounded_send(()).unwrap();
        cx.run_until_parked();
        assert_eq!(state(&secrets, cx), HELD);
        assert_eq!(is_open(&secrets, cx), Ok(false));
        let mut second = resolve(&[("K", "openai")], cx);
        cx.run_until_parked();
        assert_eq!(answered(&mut second), None);
        assert_eq!(prompts(&secrets, cx), 1);
        assert_eq!(state(&secrets, cx), HELD);
    }

    /// `secrets`' "Workstation lock while the prompt shows", with the lock
    /// before the unlock's task started: no prompt shows, the unlock ends
    /// as a dismissed one, and the store stays locked. A new Unlock waits
    /// for the lock's forget, then prompts.
    #[gpui::test]
    fn a_workstation_lock_cancels_the_prompt_before_it_shows(cx: &mut TestAppContext) {
        let (secrets, _locks) = installed(fixture(true, vec![Outcome::Accept], &[("openai", "sk-1")]), cx);
        let mut start = resolve(&[("K", "openai")], cx);
        cx.run_until_parked();
        assert_eq!(answered(&mut start), None, "waiting");
        let stand_in = |cx: &mut TestAppContext| {
            secrets.read_with(cx, |s, _| {
                let stand_in = s.store().as_stand_in().unwrap();
                (stand_in.prompts_shown(), stand_in.prompts_cancelled())
            })
        };
        cx.update(Secrets::ask_unlock);
        cx.update(Secrets::simulate_workstation_lock);
        assert_eq!(state(&secrets, cx), HELD);
        assert_eq!(warning(&secrets, cx), Some(WindowWarning::Locked(Some(UnlockFailure::Dismissed))));
        cx.run_until_parked();
        assert_eq!(stand_in(cx), (0, 1), "cancelled before it showed: not a shown prompt");
        assert_eq!(is_open(&secrets, cx), Ok(false));
        assert_eq!(state(&secrets, cx), HELD);
        // Asked again before the cancelled one answered.
        cx.update(Secrets::ask_unlock);
        cx.update(Secrets::simulate_workstation_lock);
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        assert_eq!(stand_in(cx), (1, 2));
        assert_eq!(state(&secrets, cx), OPEN_HELD, "the last prompt's answer");
        assert_eq!(warning(&secrets, cx), None);
        assert_eq!(answered(&mut start).map(|(env, _)| env), Some(vec![("K".into(), "sk-1".into())]));
    }

    /// B1 of the change's review: a workstation lock's forget that runs
    /// while an accepted prompt is answering wins. The store stays locked,
    /// the lock says so, and the next start waits, with no second
    /// prompt.
    #[gpui::test]
    fn a_lock_racing_a_successful_prompt_leaves_the_store_locked(cx: &mut TestAppContext) {
        let (secrets, locks) = installed(fixture(true, vec![Outcome::Accept], &[("openai", "sk-1")]), cx);
        cx.update(Secrets::ask_recheck);
        cx.run_until_parked();
        secrets.read_with(cx, |s, _| s.store().as_stand_in().unwrap().forget_during_next_prompt());
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        // The lock's own message arrives after the prompt answered.
        locks.unbounded_send(()).unwrap();
        cx.run_until_parked();
        assert_eq!(is_open(&secrets, cx), Ok(false));
        assert_eq!(state(&secrets, cx), HELD);
        assert!(offers(&secrets, cx));
        let mut start = resolve(&[("K", "openai")], cx);
        cx.run_until_parked();
        assert_eq!(answered(&mut start), None);
        assert_eq!(prompts(&secrets, cx), 1);
    }

    /// The settings' writes: the first secret's Save in an empty locked
    /// store prompts and gets the store; with secrets held and locked a
    /// write is refused with no prompt; open, at once; no store, why.
    #[gpui::test]
    fn only_the_first_secrets_save_asks_for_the_unlock(cx: &mut TestAppContext) {
        // Before the check answered: the Save checks first, finds none, and
        // prompts.
        let (secrets, _locks) = installed(fixture(true, vec![Outcome::Accept], &[]), cx);
        let mut first = cx.update(Secrets::unlocked);
        assert_eq!(state(&secrets, cx), LockState::CheckingFirst);
        cx.run_until_parked();
        assert!(matches!(first.try_recv(), Ok(Some(Ok(_)))));
        assert_eq!(prompts(&secrets, cx), 1);
        let mut open = cx.update(Secrets::unlocked);
        assert!(matches!(open.try_recv(), Ok(Some(Ok(_)))), "open already: at once");

        // S3 of the change's review: a Save before the check answered, into
        // a store that holds a secret, is refused with no prompt.
        let (secrets, _locks) = installed(fixture(true, vec![Outcome::Accept], &[("openai", "sk-1")]), cx);
        let mut early = cx.update(Secrets::unlocked);
        cx.run_until_parked();
        assert!(matches!(early.try_recv(), Ok(Some(Err(StoreError::Locked)))));
        assert_eq!(prompts(&secrets, cx), 0);
        assert_eq!(state(&secrets, cx), HELD);
        let mut refused = cx.update(Secrets::unlocked);
        assert!(matches!(refused.try_recv(), Ok(Some(Err(StoreError::Locked)))));
        cx.run_until_parked();
        assert_eq!(prompts(&secrets, cx), 0);

        let (secrets, _locks) = installed(fixture(true, vec![Outcome::Dismiss], &[]), cx);
        let mut dismissed = cx.update(Secrets::unlocked);
        cx.run_until_parked();
        assert!(matches!(dismissed.try_recv(), Ok(Some(Err(StoreError::Dismissed)))));
        assert_eq!(warning(&secrets, cx), None, "no secret held: no warning");

        let mut missing = fixture(true, Vec::new(), &[]);
        missing.unavailable = Some(Missing::NoSecretService);
        let (_secrets, _locks) = installed(missing, cx);
        let mut none = cx.update(Secrets::unlocked);
        assert!(matches!(none.try_recv(), Ok(Some(Err(StoreError::Unavailable(Unavailable::NoSecretService))))));
    }

    /// `brindle secret` handed to the instance: refused while locked, with
    /// no prompt; carried out while unlocked, after which the lock knows
    /// the store holds a secret.
    #[gpui::test]
    fn a_request_from_another_process_is_carried_out_only_while_unlocked(cx: &mut TestAppContext) {
        let (secrets, _locks) = installed(fixture(true, vec![Outcome::Accept], &[("github", "ghp-1")]), cx);
        let set = || SecretRequest::Set { name: SecretName::parse("openai").unwrap(), value: SecretValue::new("sk-1".into()) };
        let mut locked = cx.update(|cx| Secrets::carry_out(set(), cx));
        assert!(matches!(locked.try_recv(), Ok(Some(Err(StoreError::Locked)))));
        assert_eq!(prompts(&secrets, cx), 0);
        cx.update(Secrets::ask_recheck);
        cx.run_until_parked();
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        let mut done = cx.update(|cx| Secrets::carry_out(set(), cx));
        cx.run_until_parked();
        assert!(matches!(done.try_recv(), Ok(Some(Ok(())))));
        assert_eq!(secrets.read_with(cx, |s, _| s.store().as_stand_in().unwrap().value("openai")), Some("sk-1".into()));
        assert_eq!(state(&secrets, cx), OPEN_HELD);
    }

    /// Review S5: a locked store that isn't listed (Linux) is never
    /// searched. A start's read with no saved flag counts its own mapping
    /// as a secret held: it waits, and the warning offers Unlock. With the flag saying none, the secret is missing and nothing
    /// warns.
    #[gpui::test]
    fn a_locked_store_that_isnt_listed_reads_the_flag_else_the_mapping(cx: &mut TestAppContext) {
        let (secrets, _locks) = installed_over(unlisted(&[("openai", "sk-1")], None), cx);
        let mut start = resolve(&[("OPENAI_API_KEY", "openai")], cx);
        cx.run_until_parked();
        assert_eq!(answered(&mut start), None);
        assert_eq!(state(&secrets, cx), HELD);
        assert_eq!(warning(&secrets, cx), Some(WindowWarning::Locked(None)));
        assert!(offers(&secrets, cx));
        assert_eq!(saved_flag(&secrets, cx), None, "nothing listed: nothing saved");

        let (secrets, _locks) = installed_over(unlisted(&[], Some(false)), cx);
        let mut start = resolve(&[("OPENAI_API_KEY", "openai")], cx);
        cx.run_until_parked();
        assert_eq!(answered(&mut start), Some((Vec::new(), vec![("OPENAI_API_KEY".into(), UnsetReason::NotInStore)])));
        assert_eq!(state(&secrets, cx), LockState::Locked { held: Held::Empty });
        assert_eq!(warning(&secrets, cx), None);
        assert!(!offers(&secrets, cx));
        assert_eq!(prompts(&secrets, cx), 0);
    }

    /// Review S5: with no flag and no secret mapped (no config here), a
    /// check can't tell whether the locked store holds a secret: no Unlock
    /// is offered, and the person's Unlock prompts nothing. The first
    /// secret's Save is the person's own, and prompts. Once open, the
    /// listing saves the flag, and a delete of the last secret saves it as
    /// none.
    #[gpui::test]
    fn with_neither_flag_nor_mapping_nothing_is_offered_until_a_listing_saves_the_flag(cx: &mut TestAppContext) {
        let (secrets, _locks) = installed_over(unlisted(&[("openai", "sk-1")], None), cx);
        cx.update(Secrets::ask_recheck);
        cx.run_until_parked();
        assert_eq!(state(&secrets, cx), LockState::START);
        assert!(!offers(&secrets, cx));
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        assert_eq!((state(&secrets, cx), prompts(&secrets, cx)), (LockState::START, 0));

        let mut save = cx.update(Secrets::unlocked);
        cx.run_until_parked();
        assert!(matches!(save.try_recv(), Ok(Some(Ok(_)))), "the Save's own prompt opened the store");
        assert_eq!(prompts(&secrets, cx), 1);
        cx.update(Secrets::ask_recheck);
        cx.run_until_parked();
        assert_eq!(saved_flag(&secrets, cx), Some(true), "the open store's listing saved it");
        assert_eq!(state(&secrets, cx), LockState::Unlocked { held: Held::Secrets });
        let store = secrets.read_with(cx, |secrets, _| secrets.store().clone());
        store.delete(&SecretName::parse("openai").unwrap()).unwrap();
        assert_eq!(store.saved_flag(), Some(false), "the delete's listing saved none");
        store.set(&SecretName::parse("github").unwrap(), &SecretValue::new("ghp".into())).unwrap();
        assert_eq!(store.saved_flag(), Some(true), "the set saved it");
    }

    /// Review S5: `brindle secret list` handed to the instance where a
    /// locked store isn't listed: refused while locked, with no prompt;
    /// listed while unlocked. A store its provider locked meanwhile answers
    /// locked, never searched, and locks the lock again.
    #[gpui::test]
    fn a_list_from_another_process_is_answered_only_while_unlocked(cx: &mut TestAppContext) {
        let (secrets, _locks) = installed_over(unlisted(&[("openai", "sk-1")], Some(true)), cx);
        let mut locked = cx.update(Secrets::list_for_request);
        assert!(matches!(locked.try_recv(), Ok(Some(Err(StoreError::Locked)))));
        cx.update(Secrets::ask_recheck);
        cx.run_until_parked();
        assert_eq!(state(&secrets, cx), HELD, "the flag");
        cx.update(Secrets::ask_unlock);
        cx.run_until_parked();
        let mut listed = cx.update(Secrets::list_for_request);
        cx.run_until_parked();
        assert_eq!(listed.try_recv().ok().flatten(), Some(Ok(vec![SecretName::parse("openai").unwrap()])));
        secrets.read_with(cx, |s, _| s.store().as_stand_in().unwrap().relock());
        let mut relocked = cx.update(Secrets::list_for_request);
        cx.run_until_parked();
        assert!(matches!(relocked.try_recv(), Ok(Some(Err(StoreError::Locked)))));
        assert_eq!(state(&secrets, cx), HELD, "locked again, the flag still saying held");
        assert_eq!(prompts(&secrets, cx), 1);
    }

    /// Without installed secrets a start goes without at once.
    #[gpui::test]
    fn without_secrets_installed_a_start_goes_without(cx: &mut TestAppContext) {
        let mut start = resolve(&[("K", "openai")], cx);
        assert_eq!(answered(&mut start).map(|(env, unset)| (env.len(), unset.len())), Some((0, 1)));
    }
}
