//! The workstation-lock seam (OpenSpec change `env-secrets`, decision 5):
//! each platform's module exports `watch`, which reports each lock of the
//! workstation on a channel until the program ends. On Linux it is
//! systemd-logind's `Lock` signal and `LockedHint` property for this
//! session ([`linux`]), on Windows `WTS_SESSION_LOCK` on a message-only
//! window ([`windows`]); elsewhere, and without logind, nothing comes, and
//! an unlock lasts the run.

use futures::channel::mpsc::UnboundedReceiver;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(any(target_os = "linux", windows)))]
mod other;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(not(any(target_os = "linux", windows)))]
use other as platform;
#[cfg(windows)]
use windows as platform;

/// The workstation's locks, one item each, from a thread of the seam's own.
pub fn watch() -> UnboundedReceiver<()> {
    platform::watch()
}

/// Whether a logind session signal says the session locked: its `Lock`
/// signal, or a `PropertiesChanged` setting `LockedHint` to true
/// (`locked_hint`, absent when the change leaves it out). Pure, so it is
/// tested on every platform.
#[cfg(any(target_os = "linux", test))]
pub fn logind_locked(member: &str, locked_hint: Option<bool>) -> bool {
    match member {
        "Lock" => true,
        "PropertiesChanged" => locked_hint == Some(true),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_signal_or_a_true_locked_hint_is_a_lock() {
        assert!(logind_locked("Lock", None));
        assert!(logind_locked("PropertiesChanged", Some(true)));
        assert!(!logind_locked("PropertiesChanged", Some(false)));
        assert!(!logind_locked("PropertiesChanged", None));
        assert!(!logind_locked("Unlock", None));
    }
}
