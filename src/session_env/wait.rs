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
/// and, once a read has failed, why it still waits.
#[derive(Debug)]
pub struct Waits<T> {
    starts: Vec<Start<T>>,
    asked: u64,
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
        Self { starts: Vec::new(), asked: 0 }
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

    /// A read ended. When it worked, every start still wanted goes on, and
    /// is returned to be answered; when it failed with `why`, every start
    /// keeps waiting and says so. A start no longer `live` (its zone closed)
    /// is dropped either way, so it starts nothing.
    pub fn settled(&mut self, read: Result<(), String>, live: impl Fn(&T) -> bool) -> Vec<T> {
        self.starts.retain(|start| live(&start.held));
        match read {
            Ok(()) => self.starts.drain(..).map(|start| start.held).collect(),
            Err(why) => {
                for start in &mut self.starts {
                    start.why = Some(why.clone());
                }
                Vec::new()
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

    #[test]
    fn a_start_that_asked_has_no_reason_until_a_read_fails() {
        let mut waits = Waits::default();
        let first = waits.add("first");
        assert_eq!(waits.why(first), None, "its first read is still to end");
        assert!(waits.settled(Err("no profile".into()), always).is_empty());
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
        assert!(waits.settled(Err("first".into()), always).is_empty());
        assert!(waits.settled(Err("second".into()), always).is_empty());
        assert_eq!((waits.why(a), waits.why(b), waits.len()), (Some("second"), Some("second"), 2));
    }

    /// A working read starts every start waiting, whichever window asked,
    /// once, and none waits after it.
    #[test]
    fn a_working_read_starts_every_waiting_start_once() {
        let mut waits = Waits::default();
        let (a, b) = (waits.add("a"), waits.add("b"));
        waits.settled(Err("down".into()), always);
        assert_eq!(waits.settled(Ok(()), always), ["a", "b"]);
        assert_eq!((waits.why(a), waits.why(b), waits.len()), (None, None, 0));
        assert!(waits.settled(Ok(()), always).is_empty(), "none left to answer twice");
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
        assert_eq!(waits.settled(Ok(()), live), ["open"]);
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
