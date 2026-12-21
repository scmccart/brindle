//! A start's secrets (OpenSpec change `env-secrets`, decision 6): what a
//! terminal's or an agent's start wants from the store, asked of
//! [`Secrets`] on the UI thread and handed to the session's thread, which
//! lays the values over the request's environment before it sends it.
//!
//! A start that wants no secret makes none of this, and keeps its
//! synchronous path. One that does waits on the session's thread, never
//! on this one (`process R13`), for a read of the store without a prompt
//! (OpenSpec changes `secrets-unlock-on-request` and
//! `secrets-editors-and-global-switch`): while the store is locked and
//! holds a secret the start waits for the person's Unlock, and a limit
//! reader is skipped instead. Dropping its owner drops the
//! answer, and the session's thread then spawns nothing.

use std::collections::BTreeMap;
use std::sync::mpsc;

use futures::channel::oneshot;
use gpui::{App, Context, Task};

use crate::config::{Config, Profile};
use crate::secrets::notices;
use crate::secrets::{Secrets, StartId, WaitingFor};
use crate::secrets::names::{EnvVar, SecretName};
use crate::secrets::plan::Resolved;
use crate::server::Host;

/// The UI thread's side: the answer to come, and where it goes on.
pub struct Asked {
    id: StartId,
    answer: oneshot::Receiver<Resolved>,
    forward: mpsc::Sender<Resolved>,
}

impl Asked {
    /// Which start this is, for [`waiting`].
    pub fn id(&self) -> StartId {
        self.id
    }
}

/// What the start `id` waits for, while it waits: what its zone's overlay
/// says. Reads the entity; no store, no IO.
pub fn waiting(id: StartId, cx: &App) -> Option<WaitingFor> {
    Secrets::global(cx)?.read(cx).waiting_for(id)
}

/// The session's thread's side.
pub struct OnThread {
    receive: mpsc::Receiver<Resolved>,
    ignore_case: bool,
}

impl OnThread {
    /// Waits for the start's secrets and lays them over `env`; `None` when
    /// the start was dropped meanwhile.
    pub fn fill(self, env: &mut BTreeMap<String, String>) -> Option<()> {
        let resolved = self.receive.recv().ok()?;
        crate::session_env::with_secrets(env, &resolved, self.ignore_case);
        Some(())
    }
}

/// What a start wants from the store, before it is asked.
pub struct Wanted {
    wanted: Vec<(EnvVar, SecretName)>,
    ignore_case: bool,
}

/// What a start of `profile` on `host` wants from the store, by `config`'s
/// scopes; `None` when it wants nothing.
pub fn wanted(config: &Config, profile: &Profile, host: &Host) -> Option<Wanted> {
    let (remote, ignore_case) = match host {
        Host::Local => (None, crate::session_env::LOCAL_ENV_IGNORES_CASE),
        Host::Remote { name, .. } => (config.remote(name), false),
    };
    let plan = crate::session_env::start_env(config, remote, profile, ignore_case);
    plan.needs_secrets().then_some(Wanted { wanted: plan.wanted, ignore_case })
}

/// Asks [`Secrets`] for what a start wants.
pub fn ask(wanted: Wanted, cx: &mut App) -> (Asked, OnThread) {
    let Wanted { wanted, ignore_case } = wanted;
    let (id, answer) = Secrets::start(wanted, cx);
    let (forward, receive) = mpsc::channel();
    (Asked { id, answer, forward }, OnThread { receive, ignore_case })
}

/// Passes the answer on to the session's thread once it comes, after
/// `answered` has told its owner, with the line naming the variables the
/// start goes without when there are any. The task is the owner's to
/// keep: dropped, the start is dropped.
pub fn forward<T: 'static>(
    asked: Asked,
    answered: impl FnOnce(&mut T, Option<&str>, &mut Context<T>) + 'static,
    cx: &mut Context<T>,
) -> Task<()> {
    let Asked { answer, forward, .. } = asked;
    cx.spawn(async move |this, cx| {
        let Ok(resolved) = answer.await else { return };
        let line = notices::unset_line(&resolved.unset);
        let shown = this.update(cx, |this, cx| answered(this, line.as_deref(), cx));
        if shown.is_ok() {
            let _ = forward.send(resolved);
        }
    })
}

/// A start sent from this thread once its secrets come (an agent's
/// restart, which goes through the running session, and a limit reader):
/// how to lay the answer over the request's environment.
pub struct Here {
    ignore_case: bool,
}

impl Here {
    /// Lays `resolved` over `env`.
    pub fn fill(&self, env: &mut BTreeMap<String, String>, resolved: &Resolved) {
        crate::session_env::with_secrets(env, resolved, self.ignore_case);
    }

    /// The line naming the variables `resolved` goes without, if any.
    pub fn unset_line(resolved: &Resolved) -> Option<String> {
        notices::unset_line(&resolved.unset)
    }
}

/// Asks [`Secrets`] for what a start sent from this thread wants (an
/// agent's restart), and gives the answer to come: read without a prompt
/// as every start's is, and held for an Unlock while secrets are locked.
pub fn ask_here(wanted: Wanted, cx: &mut App) -> (Here, StartId, oneshot::Receiver<Resolved>) {
    let Wanted { wanted, ignore_case } = wanted;
    let (id, answer) = Secrets::start(wanted, cx);
    (Here { ignore_case }, id, answer)
}

/// [`ask_here`] for a limit reader (an Antigravity zone's, the Usage
/// section's), which doesn't wait: `None` while the start would wait for
/// an Unlock, and the reader is asked for again at its next trigger.
pub fn ask_reader(wanted: Wanted, cx: &mut App) -> Option<(Here, oneshot::Receiver<Resolved>)> {
    if Secrets::gate_now(cx).waits() {
        return None;
    }
    // A read that finds the store locked doesn't hold this start for an
    // Unlock ([`Secrets::start_unheld`]): its answer is cancelled, and the
    // caller skips the reader.
    let Wanted { wanted, ignore_case } = wanted;
    let (_, answer) = Secrets::start_unheld(wanted, cx);
    Some((Here { ignore_case }, answer))
}
