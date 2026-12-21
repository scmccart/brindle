//! A local start's base environment (OpenSpec change
//! `windows-env-from-registry`): read off the UI thread (`process R13`),
//! and what a start does when it can't be read.
//!
//! [`BaseSource`] is the seam's read ([`crate::session_env::local_base`])
//! behind a global, so a window test can stand in a source that fails or
//! gives chosen variables; a window without one reads the real thing.
//!
//! A local start whose base can fail ([`BaseSource::reads_inline`] says
//! it can't) asks [`BaseWaits`], the app's one entity, for the base
//! ([`plan`], [`Deferred::ask`], [`ask_here`]): it reads in the background
//! and answers every start waiting for it. When the read fails nothing
//! starts: each start stays held, its zone shows the reason with Check again
//! ([`BaseWaits::ask_recheck`]), and a read that works answers every start
//! waiting, in every window (decision 4). A start held by secrets asks only
//! once they come, so the program gets the variables as they are then, and
//! any overlay shows a read made after the unlock. The thread that starts
//! the session lays the request's own entries (Brindle's terminal defaults,
//! the profile's `env`, then the secrets) over what it gets.
//!
//! A start whose base can't fail (Linux: Brindle's own environment) never
//! asks: its session's thread reads it inline, as it always did, with no
//! round trip through the UI thread.

use std::sync::Arc;
use std::sync::mpsc;

use futures::channel::oneshot;
use gpui::{App, AppContext as _, Context, Entity, Global, Subscription, Task};

use crate::session_env::wait::{StartId, Waits};
use crate::session_env::{self, BaseEnvError, LocalBase};

/// Which start waits for the base: what its zone asks [`waiting`] about.
pub type BaseStartId = StartId;

/// Where a start gets its base environment.
#[derive(Clone)]
pub struct BaseSource {
    read: Arc<dyn Fn() -> Result<LocalBase, BaseEnvError> + Send + Sync>,
    /// Whether the read can't fail, so a start reads it inline on its
    /// session's thread instead of waiting for the entity.
    inline: bool,
}

impl Global for BaseSource {}

impl BaseSource {
    /// The window's source: the one a test set, else the real read.
    pub fn get(cx: &App) -> Self {
        cx.try_global::<Self>().cloned().unwrap_or_else(Self::real)
    }

    /// The seam's read: Brindle's own environment on Linux, the user's
    /// current variables on Windows. Where the seam says it can't fail, a
    /// start reads it inline ([`BaseSource::reads_inline`]).
    pub fn real() -> Self {
        Self { read: Arc::new(session_env::local_base), inline: !session_env::local_base_can_fail() }
    }

    /// A source that gives what `read` does, for a test. It can fail, so a
    /// start waits for the entity's read.
    #[cfg(test)]
    pub fn standing_in(read: impl Fn() -> Result<LocalBase, BaseEnvError> + Send + Sync + 'static) -> Self {
        Self { read: Arc::new(read), inline: false }
    }

    /// Whether a start reads this source inline on its session's thread: its
    /// read can't fail, so nothing waits and nothing goes through the UI
    /// thread.
    pub fn reads_inline(&self) -> bool {
        self.inline
    }

    /// Reads the base now. Blocks for a registry read on Windows: call it
    /// off the UI thread.
    pub fn read(&self) -> Result<LocalBase, BaseEnvError> {
        (self.read)()
    }
}

/// What a start waiting for the base tells its zone: why the last read
/// failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseWaiting {
    pub reason: String,
}

/// The app's one entity holding the starts that wait for the base
/// environment. It reads in the background, one read at a time: each start's
/// ask and each Check again begin one when none runs, and a read that works
/// answers every start held, while one that fails keeps them held with its
/// reason. An ask made while a read runs is followed by another read if that
/// one fails ([`Waits::want_read`]), so a press is never lost to it.
pub struct BaseWaits {
    waits: Waits<oneshot::Sender<LocalBase>>,
    /// The read under way, while one is: [`Waits`] says whether one runs.
    reading: Option<Task<()>>,
}

/// The installed [`BaseWaits`].
struct Installed(Entity<BaseWaits>);

impl Global for Installed {}

impl BaseWaits {
    /// The app's entity, made at the first ask.
    fn entity(cx: &mut App) -> Entity<Self> {
        if let Some(installed) = cx.try_global::<Installed>() {
            return installed.0.clone();
        }
        let entity = cx.new(|_| Self { waits: Waits::default(), reading: None });
        cx.set_global(Installed(entity.clone()));
        entity
    }

    /// The app's entity, if any start asked yet.
    pub fn global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<Installed>().map(|installed| installed.0.clone())
    }

    /// A local start asks for the base: the answer comes once a read works.
    pub fn start(cx: &mut App) -> (BaseStartId, oneshot::Receiver<LocalBase>) {
        let entity = Self::entity(cx);
        entity.update(cx, |waits, cx| waits.begin(cx))
    }

    /// Reads the base again, without another start asking: the zone's
    /// Check again.
    pub fn ask_recheck(cx: &mut App) {
        if let Some(entity) = Self::global(cx) {
            entity.update(cx, |waits, cx| waits.read(cx));
        }
    }

    /// Why the start `id` waits, once a read failed for it.
    pub fn waiting_for(&self, id: BaseStartId) -> Option<BaseWaiting> {
        self.waits.why(id).map(|reason| BaseWaiting { reason: reason.to_string() })
    }

    /// How many starts wait.
    #[cfg(test)]
    pub fn waiting_len(&self) -> usize {
        self.waits.len()
    }

    fn begin(&mut self, cx: &mut Context<Self>) -> (BaseStartId, oneshot::Receiver<LocalBase>) {
        let (send, answer) = oneshot::channel();
        let id = self.waits.add(send);
        self.read(cx);
        (id, answer)
    }

    /// A read is asked for: begins one in the background unless one runs, in
    /// which case another follows it should it fail.
    fn read(&mut self, cx: &mut Context<Self>) {
        if self.waits.want_read() {
            self.begin_read(cx);
        }
    }

    /// Reads the base in the background, then settles.
    fn begin_read(&mut self, cx: &mut Context<Self>) {
        let source = BaseSource::get(cx);
        let reading = cx.background_spawn(async move { source.read() });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = reading.await;
            this.update(cx, |this, cx| this.settle(read, cx)).ok();
        }));
    }

    /// A read ended: starts go on with the base, or keep waiting with why,
    /// and a read asked for meanwhile follows a failure.
    fn settle(&mut self, read: Result<LocalBase, BaseEnvError>, cx: &mut Context<Self>) {
        let live = |send: &oneshot::Sender<LocalBase>| !send.is_canceled();
        let (outcome, base) = match read {
            Ok(base) => (Ok(()), Some(base)),
            Err(error) => {
                log::warn!("couldn't read the user's environment variables; local starts wait: {error}");
                (Err(error.to_string()), None)
            }
        };
        let settled = self.waits.settled(outcome, live);
        if let Some(base) = base {
            for start in settled.go_on {
                // A start dropped since is no longer there to answer.
                let _ = start.send(base.clone());
            }
        }
        if settled.read_again {
            self.begin_read(cx);
        } else {
            self.reading = None;
        }
        cx.notify();
    }
}

/// What the start `id` waits for, while it waits: what its zone's overlay
/// says. Reads the entity; no read, no IO.
pub fn waiting(id: BaseStartId, cx: &App) -> Option<BaseWaiting> {
    BaseWaits::global(cx)?.read(cx).waiting_for(id)
}

/// The UI thread's side of a start that waits on its session's thread: the
/// answer to come, and where it goes on.
pub struct Asked {
    id: BaseStartId,
    answer: oneshot::Receiver<LocalBase>,
    forward: mpsc::Sender<LocalBase>,
}

impl Asked {
    /// Which start this is, for [`waiting`].
    pub fn id(&self) -> BaseStartId {
        self.id
    }
}

/// The session's thread's side of a start that waits for the entity.
pub struct OnThread {
    receive: mpsc::Receiver<LocalBase>,
}

impl OnThread {
    /// A session thread's side over `receive`, for a test.
    #[cfg(test)]
    pub fn for_test(receive: mpsc::Receiver<LocalBase>) -> Self {
        Self { receive }
    }

    /// Waits for the base; `None` when the start was dropped meanwhile.
    pub fn take(self) -> Option<LocalBase> {
        self.receive.recv().ok()
    }
}

/// How a local start's session thread gets its base: it reads it itself
/// when that can't fail, and otherwise waits for the one the entity read.
pub enum Base {
    /// The read can't fail ([`BaseSource::reads_inline`]): the thread reads
    /// the source, as it always did.
    Inline(BaseSource),
    /// The read can fail: the thread waits for the base the zone's start
    /// was answered with ([`Deferred::ask`], [`forward`]).
    Held(OnThread),
}

impl Base {
    /// The base, on the session's thread: read here, or waited for. `None`
    /// when the start was dropped meanwhile. An inline read that fails
    /// after all (the stand-in switched on since the start was planned) ends
    /// the start with an error in the log: it never falls back to Brindle's
    /// own environment.
    pub fn take(self) -> Option<LocalBase> {
        match self {
            Self::Inline(source) => source
                .read()
                .inspect_err(|error| log::error!("couldn't read the user's environment variables, which couldn't fail: {error}"))
                .ok(),
            Self::Held(on_thread) => on_thread.take(),
        }
    }
}

/// A start planned to wait for the base, which hasn't asked for it yet: it
/// asks once nothing else holds it back ([`Deferred::ask`]), so its read
/// is made then.
pub struct Deferred {
    forward: mpsc::Sender<LocalBase>,
}

impl Deferred {
    /// The start asks for its base now ([`BaseWaits::start`]), to be handed
    /// to the session's thread.
    pub fn ask(self, cx: &mut App) -> Asked {
        let (id, answer) = BaseWaits::start(cx);
        Asked { id, answer, forward: self.forward }
    }
}

/// Plans how a local start gets its base: [`Base::Inline`] when it can't
/// fail, nothing more to do; otherwise the session thread's side, and a
/// [`Deferred`] ask the zone makes when its secrets (if any) no longer hold
/// the start back.
pub fn plan(cx: &App) -> (Base, Option<Deferred>) {
    let source = BaseSource::get(cx);
    if source.reads_inline() {
        return (Base::Inline(source), None);
    }
    let (forward, receive) = mpsc::channel();
    (Base::Held(OnThread { receive }), Some(Deferred { forward }))
}

/// A zone's follow of its start's wait for the base: the start's id, and the
/// subscription that redraws the zone as a read fails or works. They come
/// and go together.
pub struct BaseFollow {
    id: BaseStartId,
    _watch: Option<Subscription>,
}

impl BaseFollow {
    /// Follows the start `id` from the zone `cx` belongs to.
    pub fn new<T: 'static>(id: BaseStartId, cx: &mut Context<T>) -> Self {
        let _watch = BaseWaits::global(cx).map(|waits| cx.observe(&waits, |_, _, cx| cx.notify()));
        Self { id, _watch }
    }

    /// Which start the zone follows, for [`waiting`].
    pub fn id(&self) -> BaseStartId {
        self.id
    }
}

/// Passes the base on to the session's thread once it comes, after
/// `answered` has told its owner. The task is the owner's to keep: dropped,
/// the start is dropped.
pub fn forward<T: 'static>(
    asked: Asked,
    answered: impl FnOnce(&mut T, &mut Context<T>) + 'static,
    cx: &mut Context<T>,
) -> Task<()> {
    let Asked { answer, forward, .. } = asked;
    cx.spawn(async move |this, cx| {
        let Ok(base) = answer.await else { return };
        let shown = this.update(cx, |this, cx| answered(this, cx));
        if shown.is_ok() {
            let _ = forward.send(base);
        }
    })
}

/// A local start asks for its base, to be used from the UI thread once it
/// comes (an agent's restart, which goes through the running session).
pub fn ask_here(cx: &mut App) -> (BaseStartId, oneshot::Receiver<LocalBase>) {
    BaseWaits::start(cx)
}
