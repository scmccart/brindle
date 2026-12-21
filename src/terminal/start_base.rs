//! A local start's base environment (OpenSpec change
//! `windows-env-from-registry`): what the start's own thread reads, never
//! the UI thread (`process R13`), when it builds the environment its
//! program runs with.
//!
//! [`BaseSource`] is the seam's read ([`crate::session_env::local_base`])
//! behind a global, so a window test can stand in a source that fails or
//! gives chosen variables; a window without one reads the real thing. The
//! thread that reads it lays the request's own entries (Brindle's terminal
//! defaults, the profile's `env`, then the secrets) over what it gives.

use std::sync::Arc;

use gpui::{App, Global};

use crate::server::Host;
use crate::session_env::{self, LocalBase};

/// Where a start gets its base environment.
#[derive(Clone)]
pub struct BaseSource(Arc<dyn Fn() -> LocalBase + Send + Sync>);

impl Global for BaseSource {}

impl BaseSource {
    /// The window's source: the one a test set, else the real read.
    pub fn get(cx: &App) -> Self {
        cx.try_global::<Self>().cloned().unwrap_or_else(Self::real)
    }

    /// The seam's read: Brindle's own environment on Linux, the user's
    /// current variables on Windows.
    pub fn real() -> Self {
        Self(Arc::new(session_env::local_base))
    }

    /// A source that gives what `read` does, for a test.
    #[cfg(test)]
    pub fn standing_in(read: impl Fn() -> LocalBase + Send + Sync + 'static) -> Self {
        Self(Arc::new(read))
    }

    /// The base of a start on `host`: read now, for a start on this machine,
    /// which blocks for a registry read on Windows. A remote start's
    /// environment is the endpoint's, so nothing is read for it.
    pub fn read_for(&self, host: &Host) -> LocalBase {
        if host.is_local() { (self.0)() } else { LocalBase::default() }
    }
}
