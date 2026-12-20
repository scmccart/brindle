//! The secret store seam (OpenSpec change `env-secrets`, decisions 3, 4
//! and 10): each platform's module ([`linux`] on the Secret Service through
//! `oo7`, [`windows`] on Credential Manager, Hello and CNG, [`other`] with no
//! store) exports an `OsStore` with the same items: `available`, `unlock`,
//! `list`, `get`, `set`, `delete` and `forget`. They block, so they run on
//! the background executor or the CLI's own thread, never on the UI thread
//! (`process R13`), and they return their failures in Brindle's terms
//! ([`StoreError`], `ports R9`). Platform types stay inside (`ports R8`).
//!
//! [`Store`] is what the rest of Brindle holds: the OS store, or the test
//! stand-in [`stand_in`] (`BRINDLE_TEST_SECRET_STORE`, in builds that honour
//! `BRINDLE_TEST_*`; a constructor argument in unit tests, `ports R10`).

use std::fmt;
use std::sync::Arc;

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
            Self::Locked => f.write_str("the secret store is locked"),
            Self::Undecryptable => f.write_str("the stored value can't be decrypted any more; re-set it"),
            Self::Failed(cause) => f.write_str(cause),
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

    /// Asks for the store's unlock: the provider's prompt on Linux, Windows
    /// Hello on Windows. Returns at once when it is open already.
    pub fn unlock(&self) -> Result<(), StoreError> {
        match &self.0 {
            Backend::Os(store) => store.unlock(),
            Backend::StandIn(store) => store.unlock(),
        }
    }

    /// The names of Brindle's secrets, sorted. Reads no value.
    pub fn list(&self) -> Result<Vec<SecretName>, StoreError> {
        match &self.0 {
            Backend::Os(store) => store.list(),
            Backend::StandIn(store) => store.list(),
        }
    }

    /// The value of `name`, or `None` when the store has no such secret.
    pub fn get(&self, name: &SecretName) -> Result<Option<SecretValue>, StoreError> {
        match &self.0 {
            Backend::Os(store) => store.get(name),
            Backend::StandIn(store) => store.get(name),
        }
    }

    /// Sets or replaces `name`'s value.
    pub fn set(&self, name: &SecretName, value: &SecretValue) -> Result<(), StoreError> {
        match &self.0 {
            Backend::Os(store) => store.set(name, value),
            Backend::StandIn(store) => store.set(name, value),
        }
    }

    /// Deletes `name`; one the store doesn't have is no failure.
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
