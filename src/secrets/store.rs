//! The secret store seam (OpenSpec changes `env-secrets`, decisions 3, 4
//! and 10, and `secrets-unlock-on-request`, decisions 3 and 4): each
//! platform's module ([`linux`] on the Secret Service through `oo7`,
//! [`windows`] on Credential Manager, Hello and CNG, [`other`] with no
//! store) exports an `OsStore` with the same items: `available`,
//! `is_open`, `has_secrets`, `list`, `get_quietly`, `set`, `delete`,
//! `unlock` and `forget`. They block, so they run on the background executor or the
//! CLI's own thread, never on the UI thread (`process R13`), and they
//! return their failures in Brindle's terms ([`StoreError`], `ports R9`).
//! Platform types stay inside (`ports R8`).
//!
//! Only `unlock` may show a prompt, and only the person's asked unlock
//! calls it; it takes a [`Cancel`], which a workstation lock fires. The
//! others never prompt: `is_open`, `has_secrets` and `list` answer while
//! the store is locked, and `get_quietly`, `set` and `delete` answer
//! [`StoreError::Locked`] rather than unlock.
//!
//! [`Store`] is what the rest of Brindle holds: the OS store, or the test
//! stand-in [`stand_in`] (`BRINDLE_TEST_SECRET_STORE`, in builds that honour
//! `BRINDLE_TEST_*`; a constructor argument in unit tests, `ports R10`).

use std::fmt;
use std::sync::Arc;

use futures::channel::oneshot;

use super::lock::Unavailable;
use super::names::{SecretName, SecretValue};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(any(target_os = "linux", windows)))]
mod other;
pub mod stand_in;
#[cfg(windows)]
mod windows;

/// The Windows store's blob, pure and tested on every platform.
#[cfg_attr(not(windows), allow(dead_code, reason = "the Windows store's"))]
pub mod blob;

/// What an unlock gained and the workstation locks it lost, pure: the
/// Windows store's key and the stand-in's open state.
pub mod key_slot;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(not(any(target_os = "linux", windows)))]
use other as platform;
#[cfg(windows)]
use windows as platform;

/// Why a store call didn't do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// There is no store.
    Unavailable(Unavailable),
    /// The unlock prompt was dismissed.
    Dismissed,
    /// The store is locked, and the call needs it unlocked.
    Locked,
    /// A stored value no longer decrypts (Windows, after the Hello key was
    /// made again): re-set it.
    #[cfg_attr(not(windows), allow(dead_code, reason = "the Windows store's"))]
    Undecryptable,
    /// Any other failure, as the store worded it.
    Failed(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(why) => write!(f, "the secret store isn't available: {}", super::notices::unavailable_reason(why)),
            Self::Dismissed => f.write_str("the unlock was dismissed"),
            Self::Locked => f.write_str("secrets are locked"),
            Self::Undecryptable => f.write_str("the stored value can't be decrypted any more; re-set it"),
            Self::Failed(cause) => f.write_str(cause),
        }
    }
}

/// Fires a [`Cancel`]: the workstation locked while the unlock's prompt
/// shows. Dropped, it fires too.
pub struct Canceller(oneshot::Sender<()>);

impl Canceller {
    pub fn cancel(self) {
        let _ = self.0.send(());
    }
}

/// What an unlock watches while its prompt shows: once it fires, the
/// unlock closes the prompt where the platform can and answers
/// [`StoreError::Dismissed`].
pub struct Cancel(Option<oneshot::Receiver<()>>);

impl Cancel {
    /// A cancel and what fires it.
    pub fn pair() -> (Canceller, Self) {
        let (send, receive) = oneshot::channel();
        (Canceller(send), Self(Some(receive)))
    }

    /// One that never fires: a test's unlock of a store already open.
    #[cfg(test)]
    pub fn never() -> Self {
        Self(None)
    }

    /// Resolves once it fires (or its [`Canceller`] is dropped); never for
    /// [`Cancel::never`]. It borrows the cancel, so [`Cancel::has_fired`]
    /// can still be asked afterwards.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code, reason = "the platform stores'"))]
    pub async fn fired(&mut self) {
        match &mut self.0 {
            Some(receive) => {
                let _ = receive.await;
            }
            None => std::future::pending::<()>().await,
        }
    }

    /// Whether it has fired already, without waiting: asked before each
    /// step of an unlock that could show a prompt (and by the stand-in,
    /// whose prompt answers at once), and again before an unlock keeps
    /// what it gained.
    pub fn has_fired(&mut self) -> bool {
        match &mut self.0 {
            Some(receive) => !matches!(receive.try_recv(), Ok(None)),
            None => false,
        }
    }
}

/// Where secrets are kept: the operating system's store, or the test
/// stand-in. Cheap to clone; every call blocks.
#[derive(Clone)]
pub struct Store(Backend);

#[derive(Clone)]
enum Backend {
    Os(Arc<platform::OsStore>),
    StandIn(Arc<stand_in::StandIn>),
}

impl Store {
    /// The operating system's store.
    pub fn os() -> Self {
        Self(Backend::Os(Arc::new(platform::OsStore::new())))
    }

    /// The test stand-in over `fixture`.
    pub fn stand_in(fixture: stand_in::Fixture) -> Self {
        Self(Backend::StandIn(Arc::new(stand_in::StandIn::new(fixture))))
    }

    /// The store this run uses: the stand-in the fixture file `switch`
    /// names when the build `honours` the `BRINDLE_TEST_*` switches
    /// ([`stand_in::fixture_path`]), else the OS store. A fixture that can't
    /// be read is an error naming the file.
    pub fn for_run(honours: bool, switch: Option<&str>) -> Result<Self, String> {
        match stand_in::fixture_path(honours, switch) {
            None => Ok(Self::os()),
            Some(path) => {
                let text = std::fs::read_to_string(&path)
                    .map_err(|error| format!("{}: reading {}: {error}", stand_in::SWITCH, path.display()))?;
                let fixture = stand_in::Fixture::parse(&text)
                    .map_err(|error| format!("{}: {}: {error}", stand_in::SWITCH, path.display()))?;
                Ok(Self::stand_in(fixture))
            }
        }
    }

    /// Whether there is a store to use, without a prompt.
    pub fn available(&self) -> Result<(), Unavailable> {
        match &self.0 {
            Backend::Os(store) => store.available(),
            Backend::StandIn(store) => store.available(),
        }
    }

    /// Asks for the store's unlock: the provider's prompt on Linux (or its
    /// new collection's, when it has no default one), Windows Hello on
    /// Windows. Returns at once when it is open already. Once `cancel`
    /// fires, the prompt is closed where the platform can, and the answer
    /// is [`StoreError::Dismissed`]. Only the person's asked unlock calls
    /// this.
    pub fn unlock(&self, cancel: Cancel) -> Result<(), StoreError> {
        match &self.0 {
            Backend::Os(store) => store.unlock(cancel),
            Backend::StandIn(store) => store.unlock(cancel),
        }
    }

    /// Whether the store holds any Brindle secret, without a prompt, and
    /// while it is locked too: what decides whether Unlock is offered.
    pub fn has_secrets(&self) -> Result<bool, StoreError> {
        match &self.0 {
            Backend::Os(store) => store.has_secrets(),
            Backend::StandIn(store) => store.has_secrets(),
        }
    }

    /// Whether the store is open already, without a prompt: a keyring
    /// collection unlocked at login, or Windows Hello's key still held.
    pub fn is_open(&self) -> Result<bool, StoreError> {
        match &self.0 {
            Backend::Os(store) => store.is_open(),
            Backend::StandIn(store) => store.is_open(),
        }
    }

    /// The names of Brindle's secrets, sorted. Reads no value, and needs no
    /// unlock.
    pub fn list(&self) -> Result<Vec<SecretName>, StoreError> {
        match &self.0 {
            Backend::Os(store) => store.list(),
            Backend::StandIn(store) => store.list(),
        }
    }

    /// The value of `name`, or `None` when the store has no such secret,
    /// read only if that needs no prompt: [`StoreError::Locked`] while the
    /// store is locked.
    pub fn get_quietly(&self, name: &SecretName) -> Result<Option<SecretValue>, StoreError> {
        match &self.0 {
            Backend::Os(store) => store.get_quietly(name),
            Backend::StandIn(store) => store.get_quietly(name),
        }
    }

    /// Sets or replaces `name`'s value, only while the store is open:
    /// [`StoreError::Locked`] otherwise, never a prompt.
    pub fn set(&self, name: &SecretName, value: &SecretValue) -> Result<(), StoreError> {
        match &self.0 {
            Backend::Os(store) => store.set(name, value),
            Backend::StandIn(store) => store.set(name, value),
        }
    }

    /// Deletes `name`, only while the store is open ([`StoreError::Locked`]
    /// otherwise, never a prompt); one the store doesn't have is no failure.
    pub fn delete(&self, name: &SecretName) -> Result<(), StoreError> {
        match &self.0 {
            Backend::Os(store) => store.delete(name),
            Backend::StandIn(store) => store.delete(name),
        }
    }

    /// Forgets what an unlock gave (the workstation locked): on Windows the
    /// derived key; on Linux nothing, the provider keeps its own lock.
    pub fn forget(&self) {
        match &self.0 {
            Backend::Os(store) => store.forget(),
            Backend::StandIn(store) => store.forget(),
        }
    }

    /// The stand-in, when this store is one: what a test reads of it.
    pub fn as_stand_in(&self) -> Option<&stand_in::StandIn> {
        match &self.0 {
            Backend::Os(_) => None,
            Backend::StandIn(store) => Some(store),
        }
    }
}
