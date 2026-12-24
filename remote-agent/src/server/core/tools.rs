//! What the core decides about a tool process (OpenSpec change
//! `agents-mcp-server`, design decisions 4, 5 and 11): which session its
//! token names, whether a call of it is looked at, and how many calls a
//! session gets.
//!
//! An agent starts that process, so what it says is judged as hostile:
//!
//! - **A refusal tells nothing.** The version is judged before the token,
//!   and a token that names nothing gets one answer, whether it is of an
//!   earlier start, of a session that ended, or was never given.
//! - **Every token is compared**, with every session's starts, whichever
//!   matches: how long an answer takes says nothing of them.
//! - **The rate is a session's**, across its starts, so a clear or a
//!   restart gives an agent no more calls.
//!
//! A whole pure module (`fcis` R1–R3; `PURE_MODULES`): the time is given.

use std::collections::VecDeque;
use std::fmt;
use std::time::{Duration, Instant};

use brindle_remote_protocol::SessionId;
use brindle_remote_protocol::client::{NegotiationError, negotiate};
use brindle_remote_protocol::tools::{BUSY, FileAnswer, OVER, PROTOCOLS, ToolHello, ToolToken};

use crate::acp::reduce::{Tools, Which};

/// How many calls that look at files a session gets within
/// [`CALLS_WITHIN`].
pub const MAX_CALLS: usize = 30;
pub const CALLS_WITHIN: Duration = Duration::from_secs(10 * 60);

/// The most tool connections open for a session at once: a call's, and one
/// that says a new process is there.
pub const MAX_CONNECTIONS: usize = 2;

/// Why a tool process is refused, in words its agent may be told: they name
/// no session, token or path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// No version both speak.
    Version(NegotiationError),
    /// Its token names no start whose calls are taken.
    Over,
    /// [`MAX_CONNECTIONS`] are open for its session.
    Busy,
    /// [`MAX_CALLS`] within [`CALLS_WITHIN`].
    TooMany,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Version(error) => error.fmt(f),
            Self::Over => f.write_str(OVER),
            Self::Busy => f.write_str(BUSY),
            Self::TooMany => write!(
                f,
                "too many files were sent in the last {} minutes; try again later",
                CALLS_WITHIN.as_secs() / 60
            ),
        }
    }
}

/// A tool process the core talks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Greeted {
    /// The session one of whose starts its token names.
    pub session: SessionId,
    pub version: u32,
}

/// Whether a tool process that said `hello` is one of `sessions`', each
/// with its tools and how many tool connections it has open.
pub fn greet<'a>(
    hello: &ToolHello,
    sessions: impl IntoIterator<Item = (SessionId, &'a Tools, usize)>,
) -> Result<Greeted, Refused> {
    let version = negotiate(hello.range(), PROTOCOLS).map_err(Refused::Version)?;
    let named = sessions.into_iter().fold(None, |found, (session, tools, open)| {
        tools.named(&hello.token).map(|_| (session, open)).or(found)
    });
    match named {
        None => Err(Refused::Over),
        Some((_, open)) if open >= MAX_CONNECTIONS => Err(Refused::Busy),
        Some((session, _)) => Ok(Greeted { session, version }),
    }
}

/// How a connection that is closing is getting on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Leaving {
    /// Its socket or pipe has all it was told, which its other side can
    /// then read even once the connection is dropped.
    pub told: bool,
    /// When it is dropped, whatever it does: the oldest's is the first.
    pub until: Instant,
}

/// Which of the connections `closing` is dropped to make room for one more:
/// the oldest of those that were told, else the oldest. So the one that
/// comes last always gets its word.
pub fn makes_room<T: Copy + Ord>(closing: impl IntoIterator<Item = (T, Leaving)>) -> Option<T> {
    closing.into_iter().min_by_key(|(id, leaving)| (!leaving.told, leaving.until, *id)).map(|(id, _)| id)
}

/// When a session's calls were taken, oldest first: at most [`MAX_CALLS`],
/// in the core's memory only, so a new core starts again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Calls(VecDeque<Instant>);

impl Calls {
    /// Counts a call at `now`, unless that is one too many.
    fn take(&mut self, now: Instant) -> bool {
        while self.0.front().is_some_and(|at| now.saturating_duration_since(*at) >= CALLS_WITHIN) {
            self.0.pop_front();
        }
        let taken = self.0.len() < MAX_CALLS;
        if taken {
            self.0.push_back(now);
        }
        taken
    }
}

/// What becomes of a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Begin {
    /// Its files are looked at.
    Look,
    /// They are being looked at already, for a connection that ended: this
    /// one gets that look's answer.
    Running,
    /// It was answered with these before.
    Again(Vec<FileAnswer>),
    Refused(Refused),
}

/// Whether call `call` of the start `token` names is looked at, `running`
/// being the calls of that start whose files are being looked at. One sent
/// again for its answer isn't counted.
pub fn begin(tools: &Tools, token: &ToolToken, call: u64, running: &[u64], calls: &mut Calls, now: Instant) -> Begin {
    let start = match tools.named(token) {
        Some(Which::Now) => tools.now(),
        // Its conversation isn't open, so it can't have been asked for files.
        Some(Which::Next) | None => None,
    };
    let Some(start) = start else {
        return Begin::Refused(Refused::Over);
    };
    if let Some(told) = start.calls().told(call) {
        return Begin::Again(told.to_vec());
    }
    if running.contains(&call) {
        return Begin::Running;
    }
    if calls.take(now) { Begin::Look } else { Begin::Refused(Refused::TooMany) }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::client::VersionRange;

    use super::*;

    fn token(n: u8) -> ToolToken {
        ToolToken::new([n; 16])
    }

    type Told<'a> = (ToolToken, &'a [(u64, FileAnswer)]);

    fn start(n: u8, told: &[(u64, FileAnswer)]) -> Told<'_> {
        (token(n), told)
    }

    fn on(now: Option<Told<'_>>, next: Option<Told<'_>>) -> Tools {
        Tools::for_test(now, next.map(|(token, _)| token))
    }

    fn hello(n: u8) -> ToolHello {
        ToolHello { min: 1, max: 1, token: token(n), build: String::new() }
    }

    #[test]
    fn a_token_names_the_session_whose_start_it_is() {
        let (one, two, off) = (on(Some(start(1, &[])), None), on(Some(start(2, &[])), Some(start(3, &[]))), Tools::Off);
        let sessions = || [(1, &one, 0), (2, &off, 0), (3, &two, 1)];
        assert_eq!(greet(&hello(1), sessions()), Ok(Greeted { session: 1, version: 1 }));
        assert_eq!(greet(&hello(2), sessions()), Ok(Greeted { session: 3, version: 1 }));
        // The start a clear has under way: its process says it is there.
        assert_eq!(greet(&hello(3), sessions()), Ok(Greeted { session: 3, version: 1 }));
    }

    /// A wrong token, an ended session's, and one never given get the same
    /// words, with sessions there or none.
    #[test]
    fn a_token_that_names_nothing_learns_nothing() {
        let one = on(Some(start(1, &[])), None);
        let refused = greet(&hello(9), [(1, &one, 0)]);
        assert_eq!(refused, Err(Refused::Over));
        assert_eq!(greet(&hello(9), [(1, &one, MAX_CONNECTIONS)]), refused, "nor that a session is busy");
        assert_eq!(greet(&hello(1), [(1, &Tools::Off, 0)]), refused);
        assert_eq!(greet(&hello(1), []), refused);
        assert_eq!(Refused::Over.to_string(), "Brindle no longer has this conversation");
        // Every bit counts.
        for bit in 0..128 {
            let mut near = [1; 16];
            near[bit / 8] ^= 1 << (bit % 8);
            let near = ToolHello { token: ToolToken::new(near), ..hello(1) };
            assert_eq!(greet(&near, [(1, &one, 0)]), refused, "bit {bit}");
        }
    }

    #[test]
    fn a_version_nobody_speaks_is_refused_before_the_token_is_looked_at() {
        let one = on(Some(start(1, &[])), None);
        let ahead = |n: u8| ToolHello { min: 2, max: 3, ..hello(n) };
        let refused = greet(&ahead(1), [(1, &one, 0)]);
        assert_eq!(greet(&ahead(9), [(1, &one, 0)]), refused, "a right token gets no other answer");
        let Err(refused) = refused else {
            panic!("no version in common");
        };
        assert_eq!(refused.to_string(), "no common protocol version: offered 2–3, supported 1");
        let newer = ToolHello { min: 1, max: 7, ..hello(1) };
        assert_eq!(greet(&newer, [(1, &one, 0)]).map(|greeted| greeted.version), Ok(1));
        assert_eq!(PROTOCOLS, VersionRange::new(1, 1));
    }

    #[test]
    fn a_session_has_two_tool_connections_at_most() {
        let one = on(Some(start(1, &[])), None);
        assert!(greet(&hello(1), [(1, &one, MAX_CONNECTIONS - 1)]).is_ok());
        assert_eq!(greet(&hello(1), [(1, &one, MAX_CONNECTIONS)]), Err(Refused::Busy));
    }

    #[test]
    fn the_oldest_that_was_told_makes_room() {
        let now = Instant::now();
        let leaving = |told, seconds| Leaving { told, until: now + Duration::from_secs(seconds) };
        assert_eq!(makes_room::<u8>([]), None);
        assert_eq!(makes_room([(1, leaving(true, 3)), (2, leaving(true, 2)), (3, leaving(false, 1))]), Some(2));
        assert_eq!(makes_room([(1, leaving(false, 3)), (2, leaving(false, 2))]), Some(2), "none was told");
        assert_eq!(makes_room([(5, leaving(true, 1)), (4, leaving(true, 1))]), Some(4));
    }

    #[test]
    fn a_call_is_looked_at_once_and_answered_the_same_again() {
        let now = Instant::now();
        let mut calls = Calls::default();
        let tools = on(Some(start(1, &[(7, FileAnswer::Shown)])), Some(start(2, &[])));
        assert_eq!(begin(&tools, &token(1), 8, &[], &mut calls, now), Begin::Look);
        assert_eq!(begin(&tools, &token(1), 8, &[8], &mut calls, now), Begin::Running);
        assert_eq!(begin(&tools, &token(1), 7, &[], &mut calls, now), Begin::Again(vec![FileAnswer::Shown]));
        assert_eq!(calls.0.len(), 1, "only the first was a call");
        // A start that isn't the conversation's: under way, over, and off.
        for (tools, n) in [(&tools, 2), (&tools, 3), (&Tools::Off, 1)] {
            assert_eq!(begin(tools, &token(n), 8, &[], &mut calls, now), Begin::Refused(Refused::Over));
        }
        assert_eq!(calls.0.len(), 1);
    }

    /// Decision 11: 30 in 10 minutes, whichever start they are of, and a
    /// repeat for its answer still answered past them.
    #[test]
    fn calls_past_the_rate_wait_for_the_oldest_to_age() {
        let begun = Instant::now();
        let at = |seconds: u64| begun + Duration::from_secs(seconds);
        let mut calls = Calls::default();
        for n in 0..MAX_CALLS as u64 {
            // A clear half way through gives no more.
            let tools = on(Some(start(if n < 15 { 1 } else { 2 }, &[])), None);
            let token = token(if n < 15 { 1 } else { 2 });
            assert_eq!(begin(&tools, &token, n, &[], &mut calls, at(n)), Begin::Look, "{n}");
        }
        let tools = on(Some(start(2, &[(29, FileAnswer::NotFound)])), None);
        let refused = Begin::Refused(Refused::TooMany);
        assert_eq!(begin(&tools, &token(2), 90, &[], &mut calls, at(100)), refused);
        assert_eq!(begin(&tools, &token(2), 90, &[], &mut calls, at(599)), refused, "a refused one doesn't count");
        assert_eq!(calls.0.len(), MAX_CALLS);
        assert_eq!(begin(&tools, &token(2), 29, &[], &mut calls, at(599)), Begin::Again(vec![FileAnswer::NotFound]));
        // The first is 10 minutes old, and then the second.
        assert_eq!(begin(&tools, &token(2), 91, &[], &mut calls, at(600)), Begin::Look);
        assert_eq!(begin(&tools, &token(2), 92, &[], &mut calls, at(600)), refused);
        assert_eq!(begin(&tools, &token(2), 92, &[], &mut calls, at(601)), Begin::Look);
        assert_eq!(
            Refused::TooMany.to_string(),
            "too many files were sent in the last 10 minutes; try again later"
        );
    }
}
