//! Helpers shared by the end-to-end and performance suites, included by
//! each with `#[path]`.

#![allow(dead_code)]

pub mod fake_agent;
pub mod server;
#[cfg(windows)]
pub mod winproc;
// Last, since `ensure!` is in reach by itself only from here on: the modules
// above take it by `use crate::ensure`.
#[macro_use]
pub mod runner;

pub use runner::{Result, Selection, self_test_shard};

/// Lines with trailing spaces and trailing empty lines removed.
pub fn trim_screen<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = lines.map(|l| l.trim_end().to_string()).collect();
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out
}

/// The longest gap between two checks of a condition: the poll period the
/// harnesses' waits had before the backoff.
pub const POLL_CAP: std::time::Duration = std::time::Duration::from_millis(100);

/// The gap before a condition's next check, after a gap of `previous`
/// (none: the first check, made at once, found nothing): 10 ms, doubling
/// to at most [`POLL_CAP`]. The same rule as the app's `next_poll`
/// (OpenSpec change `e2e-wait-backoff` decision 2), which the harness can't
/// link.
pub fn next_poll(previous: Option<std::time::Duration>) -> std::time::Duration {
    match previous {
        None => std::time::Duration::from_millis(10),
        Some(gap) => (gap * 2).min(POLL_CAP),
    }
}

/// A condition's checks on the backoff: [`Backoff::wait`] sleeps the next
/// gap ([`next_poll`]).
#[derive(Debug, Default)]
pub struct Backoff {
    gap: Option<std::time::Duration>,
}

impl Backoff {
    /// The gap the next [`Backoff::wait`] sleeps, which it then records.
    pub fn next(&mut self) -> std::time::Duration {
        let next = next_poll(self.gap);
        self.gap = Some(next);
        next
    }

    /// Sleeps the next gap.
    pub fn wait(&mut self) {
        std::thread::sleep(self.next());
    }
}

/// Both runners' check of the backoff (`--self-test`).
pub fn self_test_backoff() -> Result {
    let ms = std::time::Duration::from_millis;
    let mut backoff = Backoff::default();
    let gaps: Vec<_> = (0..6).map(|_| backoff.next()).collect();
    ensure!(gaps == [ms(10), ms(20), ms(40), ms(80), ms(100), ms(100)], "the backoff's gaps: {gaps:?}");
    for previous in [None, Some(ms(1)), Some(ms(60)), Some(ms(100)), Some(ms(5000))] {
        ensure!(next_poll(previous) <= POLL_CAP, "after {previous:?}, {:?}", next_poll(previous));
    }
    Ok(())
}
