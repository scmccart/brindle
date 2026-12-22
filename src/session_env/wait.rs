//! The starts that wait for the base environment (OpenSpec change
//! `windows-env-from-registry`, decision 4): when Windows can't build it, a
//! local start spawns nothing and waits, as a start waits for a secrets
//! unlock. What decides who waits, who goes on and what the zone says is
//! here; the entity that reads the base off the UI thread and answers each
//! start is `terminal::start_base`.
//!
//! Pure.

use crate::secrets::notices::WaitingText;

/// Which start waits: what its zone asks `terminal::start_base` about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartId(u64);

/// The starts that asked for the base, each holding `T` (what answers it),
/// and, once a read has failed, why it still waits. It also keeps whether a
/// read runs, and whether one was asked for meanwhile, so that no press of
/// Check again is lost to a read already under way.
#[derive(Debug)]
pub struct Waits<T> {
    starts: Vec<Start<T>>,
    asked: u64,
    /// A read is under way.
    reading: bool,
    /// A read was asked for while one ran, which that one can't answer if
    /// it fails.
    again: bool,
}

/// What a read's end settles.
#[derive(Debug, PartialEq, Eq)]
pub struct Settled<T> {
    /// The starts that go on, each to be answered once.
    pub go_on: Vec<T>,
    /// Another read begins at once (one was asked for while this one ran,
    /// and it failed): the caller starts it, and [`Waits`] counts it as
    /// under way.
    pub read_again: bool,
}

#[derive(Debug)]
struct Start<T> {
    id: StartId,
    held: T,
    /// The reason of the last read that failed since the start asked.
    why: Option<String>,
}

impl<T> Default for Waits<T> {
    fn default() -> Self {
        Self { starts: Vec::new(), asked: 0, reading: false, again: false }
    }
}

impl<T> Waits<T> {
    /// A start asks for the base, holding `held` until a read works.
    pub fn add(&mut self, held: T) -> StartId {
        self.asked += 1;
        let id = StartId(self.asked);
        self.starts.push(Start { id, held, why: None });
        id
    }

    /// A read is asked for (a start's first, or Check again): `true` when
    /// the caller begins one now, none running. While one runs it is
    /// `false`, and the running read is followed by another if it fails
    /// ([`Settled::read_again`]), so the ask reads again and is never
    /// answered by a read that began before it.
    pub fn want_read(&mut self) -> bool {
        if self.reading {
            self.again = true;
            false
        } else {
            self.reading = true;
            true
        }
    }

    /// The read under way ended. When it worked, every start still wanted
    /// goes on, and is returned to be answered; when it failed with `why`,
    /// every start keeps waiting and says so, and a read asked for meanwhile
    /// follows. A start no longer `live` (its zone closed) is dropped either
    /// way, so it starts nothing.
    pub fn settled(&mut self, read: Result<(), String>, live: impl Fn(&T) -> bool) -> Settled<T> {
        self.starts.retain(|start| live(&start.held));
        let again = std::mem::take(&mut self.again);
        match read {
            Ok(()) => {
                self.reading = false;
                Settled { go_on: self.starts.drain(..).map(|start| start.held).collect(), read_again: false }
            }
            Err(why) => {
                for start in &mut self.starts {
                    start.why = Some(why.clone());
                }
                let read_again = again && !self.starts.is_empty();
                self.reading = read_again;
                Settled { go_on: Vec::new(), read_again }
            }
        }
    }

    /// Why the start `id` waits, once a read failed for it; `None` while its
    /// first read is still to end, and once it went on.
    pub fn why(&self, id: StartId) -> Option<&str> {
        self.starts.iter().find(|start| start.id == id)?.why.as_deref()
    }

    /// How many starts wait.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.starts.len()
    }
}

/// What a waiting zone's overlay says: a title, and a line naming why the
/// base couldn't be read, with the reason the system gave.
pub fn waiting_text(why: &str) -> WaitingText {
    WaitingText {
        title: "Can't read your environment variables",
        description: format!("Your current environment variables couldn't be read: {why}. It starts once they can be."),
    }
}

/// The dump's line for a zone that waits: `--- waiting-env reason="…"`.
pub fn describe(why: &str) -> String {
    format!("--- waiting-env reason={why:?}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn always(_: &&str) -> bool {
        true
    }

    /// What a failed read settles when no other read was asked for.
    fn nobody() -> Settled<&'static str> {
        Settled { go_on: Vec::new(), read_again: false }
    }

    #[test]
    fn a_start_that_asked_has_no_reason_until_a_read_fails() {
        let mut waits = Waits::default();
        let first = waits.add("first");
        assert_eq!(waits.why(first), None, "its first read is still to end");
        assert_eq!(waits.settled(Err("no profile".into()), always), nobody());
        assert_eq!(waits.why(first), Some("no profile"));
        // One that asks after the failure has no reason of its own yet.
        let second = waits.add("second");
        assert_eq!((waits.why(first), waits.why(second)), (Some("no profile"), None));
    }

    /// Check again with the read still failing: nobody starts, and the
    /// reason is the new one.
    #[test]
    fn a_failing_read_keeps_every_start_waiting_with_the_new_reason() {
        let mut waits = Waits::default();
        let (a, b) = (waits.add("a"), waits.add("b"));
        assert_eq!(waits.settled(Err("first".into()), always), nobody());
        assert_eq!(waits.settled(Err("second".into()), always), nobody());
        assert_eq!((waits.why(a), waits.why(b), waits.len()), (Some("second"), Some("second"), 2));
    }

    /// A read asked for while one runs isn't lost (`windows-env-from-registry`
    /// review S2): when the running read fails, another follows, and its
    /// reason is the one shown; when it works, it answers every start.
    #[test]
    fn a_read_asked_for_while_one_runs_follows_it_if_it_fails() {
        let mut waits = Waits::default();
        let a = waits.add("a");
        assert!(waits.want_read(), "none runs: this begins one");
        // Check again, pressed while that read runs.
        assert!(!waits.want_read(), "one runs: nothing begins");
        let settled = waits.settled(Err("first".into()), always);
        assert_eq!(settled, Settled { go_on: Vec::new(), read_again: true });
        // The follow-up read is under way, and nobody asked for another.
        assert_eq!(waits.settled(Err("second".into()), always), nobody());
        assert_eq!(waits.why(a), Some("second"));
        assert!(waits.want_read(), "none runs again");
        // Asked for during a read that then works: that read answers it.
        assert!(!waits.want_read());
        assert_eq!(waits.settled(Ok(()), always), Settled { go_on: vec!["a"], read_again: false });
        assert!(waits.want_read(), "and nothing is left over to read again");
    }

    /// No start left to answer (every zone closed): a read asked for meanwhile
    /// has nobody to read for.
    #[test]
    fn a_failed_read_with_no_start_left_reads_no_more() {
        let mut waits = Waits::default();
        waits.add("closed");
        assert!(waits.want_read());
        assert!(!waits.want_read());
        let none = |_: &&str| false;
        assert_eq!(waits.settled(Err("down".into()), none), nobody());
        assert!(waits.want_read(), "nothing running");
    }

    /// A working read starts every start waiting, whichever window asked,
    /// once, and none waits after it.
    #[test]
    fn a_working_read_starts_every_waiting_start_once() {
        let mut waits = Waits::default();
        let (a, b) = (waits.add("a"), waits.add("b"));
        waits.settled(Err("down".into()), always);
        assert_eq!(waits.settled(Ok(()), always).go_on, ["a", "b"]);
        assert_eq!((waits.why(a), waits.why(b), waits.len()), (None, None, 0));
        assert!(waits.settled(Ok(()), always).go_on.is_empty(), "none left to answer twice");
    }

    /// A zone closed while it waited starts nothing, whatever the read says.
    #[test]
    fn a_closed_zones_start_is_dropped_and_starts_nothing() {
        let mut waits = Waits::default();
        let (open, closed) = (waits.add("open"), waits.add("closed"));
        let live = |held: &&str| *held != "closed";
        waits.settled(Err("down".into()), live);
        assert_eq!((waits.why(open), waits.why(closed), waits.len()), (Some("down"), None, 1));
        let closed_again = waits.add("closed");
        assert_eq!(waits.settled(Ok(()), live).go_on, ["open"]);
        assert_eq!(waits.why(closed_again), None);
        assert_eq!(waits.len(), 0);
    }

    #[test]
    fn the_overlay_says_the_variables_couldnt_be_read_and_why() {
        let text = waiting_text("building the environment block failed: no profile");
        assert_eq!(text.title, "Can't read your environment variables");
        assert_eq!(
            text.description,
            "Your current environment variables couldn't be read: building the environment block failed: no profile. \
             It starts once they can be."
        );
        assert_eq!(describe("no profile"), "--- waiting-env reason=\"no profile\"\n");
    }
}
