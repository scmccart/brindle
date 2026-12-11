//! The background indicator's platform seam (`ports R4`): the icon and its
//! menu, Linux's fallback notification, the tray's detached start and
//! daemon step, launching Brindle for a pick, the Windows copy, and whether
//! this process is elevated. Each platform's module exports the same items:
//! `SUPPORTED`, `Indicator` (`new`, `waker`, `show`, `fail`, `close`,
//! `next`), `Waker` (`wake`), `start_detached`, `launch_step`, `daemonize`,
//! `launch` and `elevated`. What they do is decided by `tray::model` and
//! `tray::start`.

use crate::tray::model::Pick;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(any(target_os = "linux", windows)))]
mod other;
#[cfg(not(any(target_os = "linux", windows)))]
pub use other::*;

/// What wakes the tray's loop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The poll thread has an observation for it.
    Woken,
    /// The user picked from the menu or clicked the icon or notification,
    /// with the activation token a launch raises its window with, when the
    /// desktop gave one.
    Pick { pick: Pick, token: Option<String> },
}
