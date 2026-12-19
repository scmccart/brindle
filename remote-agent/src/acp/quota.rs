//! When an agent process is asked for its account's limits (OpenSpec change
//! `agents-quota-status`, design decision 4): a pure model its connection
//! (`acp::share`) holds, which the core's shell steps with the wall clock's
//! seconds and whose answer it applies (`fcis R1`, `R2`).
//!
//! - **Greeted:** asked once `initialize` is answered with `quota` offered.
//! - **A turn ended:** asked only when nothing was received since that turn
//!   began (so Claude, which pushes during a turn, is never asked after
//!   one), and at most once a [`TURN_FLOOR`]; a turn end inside the floor
//!   sets [`QuotaWatch::due`] to the floor's end, so the last turn of a
//!   burst is always caught.
//! - **A client asked:** asked unless something was received or asked in
//!   the last [`CLIENT_FLOOR`].
//! - At most one request in flight; a trigger while one is out is folded
//!   into it, and one unanswered after [`QUOTA_TIMEOUT`] is let go.
//! - An agent that doesn't offer `quota` is never asked.
//!
//! "Since that turn began" is told by the count of snapshots received, not
//! by the clock ([`QuotaMark`]): a push and a turn's start in the same
//! second are still told apart.
//!
//! Memory only: an adopted connection starts with an empty watch
//! (decision 8).
//!
//! A whole pure module (`fcis` R2, R3; `PURE_MODULES`).

/// The least time between two asks after turns, in seconds.
pub const TURN_FLOOR: u64 = 60;

/// How recent a read must be for a client's ask to be answered from it,
/// in seconds.
pub const CLIENT_FLOOR: u64 = 60;

/// How long a request may go unanswered before it is let go, in seconds.
pub const QUOTA_TIMEOUT: u64 = 10;

/// How old the snapshot the members hold may grow before a read saying the
/// same is passed on anyway, for its new time, in seconds (30 minutes):
/// well under the zone's and the section's 6-hour stale mark, so a
/// window that sits at one share for hours of reads (Codex's whole
/// percents) never reads as old, while an unchanged read sends the
/// conversation, saves the checkpoint and reports to the ledger at most
/// twice an hour.
pub const QUOTA_REFRESH: u64 = 30 * 60;

/// What may make the connection ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// The process's `initialize` was answered.
    Greeted,
    /// A member's turn ended; the watch's mark when it began.
    TurnEnded { began: QuotaMark },
    /// A client asked for fresh limits (`QUOTA_READ`).
    ClientAsked,
}

/// The connection is to send `quota/status` now, and tell the watch its
/// id ([`QuotaWatch::sent`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub struct SendQuota;

/// How many snapshots a watch had received at some moment
/// ([`QuotaWatch::mark`]): a turn's start notes it, and its end asks only
/// when none came after.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct QuotaMark(u64);

/// An ask after a turn put off to the floor's end: when, and the mark of
/// the earliest turn it stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Due {
    at: u64,
    began: QuotaMark,
}

/// When to ask one agent process for its quota.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuotaWatch {
    offered: bool,
    /// The request out, and when it was sent.
    in_flight: Option<(u64, u64)>,
    last_asked: Option<u64>,
    last_turn_ask: Option<u64>,
    last_received: Option<u64>,
    /// How many snapshots came, pushed or answered.
    receipts: u64,
    due: Option<Due>,
}

impl QuotaWatch {
    /// A watch for a process that offers quota or doesn't.
    pub fn new(offered: bool) -> QuotaWatch {
        QuotaWatch {
            offered,
            ..QuotaWatch::default()
        }
    }

    pub fn offered(&self) -> bool {
        self.offered
    }

    /// Whether a request is out.
    pub fn in_flight(&self) -> bool {
        self.in_flight.is_some()
    }

    /// Whether `id` is the request out.
    pub fn awaits(&self, id: u64) -> bool {
        self.in_flight.is_some_and(|(out, _)| out == id)
    }

    /// The mark a turn beginning now notes, for its [`Ask::TurnEnded`].
    pub fn mark(&self) -> QuotaMark {
        QuotaMark(self.receipts)
    }

    /// `ask` happened at `now`: whether to send a request.
    pub fn on(&mut self, ask: Ask, now: u64) -> Option<SendQuota> {
        if !self.offered {
            return None;
        }
        match ask {
            Ask::Greeted => self.ask(now),
            Ask::TurnEnded { began } => {
                if self.received_after(began) {
                    return None;
                }
                match self.last_turn_ask {
                    Some(last) if now < last.saturating_add(TURN_FLOOR) => {
                        let at = last.saturating_add(TURN_FLOOR);
                        let began = self.due.map_or(began, |due| due.began.min(began));
                        self.due = Some(Due { at, began });
                        None
                    }
                    Some(_) | None => {
                        let send = self.ask(now);
                        if send.is_some() || self.in_flight() {
                            self.last_turn_ask = Some(now);
                        }
                        send
                    }
                }
            }
            Ask::ClientAsked => {
                let recent = |time: Option<u64>| time.is_some_and(|time| now < time.saturating_add(CLIENT_FLOOR));
                if recent(self.last_received) || recent(self.last_asked) {
                    None
                } else {
                    self.ask(now)
                }
            }
        }
    }

    /// Whether a snapshot came after the watch was at `mark`.
    fn received_after(&self, mark: QuotaMark) -> bool {
        self.receipts > mark.0
    }

    /// Asks now unless a request is out, which the ask is folded into.
    fn ask(&mut self, now: u64) -> Option<SendQuota> {
        if self.in_flight() {
            return None;
        }
        self.last_asked = Some(now);
        Some(SendQuota)
    }

    /// The request was sent as `id` at `now`.
    pub fn sent(&mut self, id: u64, now: u64) {
        self.in_flight = Some((id, now));
        self.last_asked = Some(now);
    }

    /// A snapshot came at `now`, pushed or answered.
    pub fn received(&mut self, now: u64) {
        self.last_received = Some(now);
        self.receipts = self.receipts.saturating_add(1);
    }

    /// Request `id` was answered at `now`, with a snapshot or not: the
    /// slot is free, and an ask that fell due meanwhile goes now.
    pub fn answered(&mut self, id: u64, now: u64) -> Option<SendQuota> {
        if self.awaits(id) {
            self.in_flight = None;
        }
        self.tick(now)
    }

    /// When the shell is to [`Self::tick`] next: a put-off ask's time, or
    /// the request out's timeout.
    pub fn due(&self) -> Option<u64> {
        let timeout = self.in_flight.map(|(_, sent)| sent.saturating_add(QUOTA_TIMEOUT));
        match (self.due.map(|due| due.at), timeout) {
            (Some(at), Some(timeout)) => Some(at.min(timeout)),
            (at, timeout) => at.or(timeout),
        }
    }

    /// Time passed: a request out past [`QUOTA_TIMEOUT`] is let go, and a
    /// put-off ask whose time came asks, unless something came since its
    /// latest turn began.
    pub fn tick(&mut self, now: u64) -> Option<SendQuota> {
        if let Some((_, sent)) = self.in_flight
            && now >= sent.saturating_add(QUOTA_TIMEOUT)
        {
            self.in_flight = None;
        }
        let due = self.due.filter(|due| now >= due.at)?;
        if self.in_flight() {
            return None;
        }
        self.due = None;
        if self.received_after(due.began) {
            return None;
        }
        self.last_turn_ask = Some(now);
        self.ask(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_797_570_000;

    fn sent(watch: &mut QuotaWatch, send: Option<SendQuota>, id: u64, now: u64) {
        assert_eq!(send, Some(SendQuota), "asks at {now}");
        watch.sent(id, now);
    }

    #[test]
    fn a_greeted_process_offering_quota_is_asked_and_one_that_doesnt_never() {
        let mut watch = QuotaWatch::new(true);
        assert_eq!(watch.on(Ask::Greeted, T), Some(SendQuota));
        let mut none = QuotaWatch::new(false);
        for ask in [Ask::Greeted, Ask::TurnEnded { began: none.mark() }, Ask::ClientAsked] {
            assert_eq!(none.on(ask, T + 100), None, "{ask:?}");
        }
        assert_eq!(none.tick(T + 1000), None);
        assert_eq!(none.due(), None);
    }

    #[test]
    fn a_turn_end_asks_only_when_nothing_came_during_the_turn() {
        let mut watch = QuotaWatch::new(true);
        // Codex: nothing pushed during the turn.
        let began = watch.mark();
        let send = watch.on(Ask::TurnEnded { began }, T + 5);
        sent(&mut watch, send, 7, T + 5);
        watch.received(T + 7);
        assert_eq!(watch.answered(7, T + 7), None);
        // Claude: a push during the next turn, in the second it began.
        let began = watch.mark();
        watch.received(T + 90);
        assert_eq!(watch.on(Ask::TurnEnded { began }, T + 110), None);
        // A snapshot in the second a later turn began, but before it, isn't
        // one received during it.
        watch.received(T + 200);
        let began = watch.mark();
        assert_eq!(watch.on(Ask::TurnEnded { began }, T + 200), Some(SendQuota));
    }

    #[test]
    fn a_second_turn_end_inside_the_floor_asks_at_its_end() {
        let mut watch = QuotaWatch::new(true);
        let send = watch.on(Ask::TurnEnded { began: watch.mark() }, T + 10);
        sent(&mut watch, send, 1, T + 10);
        watch.received(T + 12);
        assert_eq!(watch.answered(1, T + 12), None);
        // Another turn, 20 s after the asked one, with no update.
        assert_eq!(watch.on(Ask::TurnEnded { began: watch.mark() }, T + 30), None);
        assert_eq!(watch.due(), Some(T + 70));
        assert_eq!(watch.tick(T + 69), None);
        let send = watch.tick(T + 70);
        sent(&mut watch, send, 2, T + 70);
        assert_eq!(watch.due(), Some(T + 80), "the request's timeout");
    }

    #[test]
    fn a_put_off_ask_is_dropped_when_a_snapshot_came_since() {
        let mut watch = QuotaWatch::new(true);
        let send = watch.on(Ask::TurnEnded { began: watch.mark() }, T + 10);
        sent(&mut watch, send, 1, T + 10);
        watch.received(T + 12);
        let _ = watch.answered(1, T + 12);
        assert_eq!(watch.on(Ask::TurnEnded { began: watch.mark() }, T + 30), None);
        watch.received(T + 40);
        assert_eq!(watch.tick(T + 70), None);
        assert_eq!(watch.due(), None);
    }

    #[test]
    fn a_client_ask_inside_the_floor_of_a_receipt_or_an_ask_doesnt_ask() {
        let mut watch = QuotaWatch::new(true);
        watch.received(T);
        assert_eq!(watch.on(Ask::ClientAsked, T + 20), None);
        assert_eq!(watch.on(Ask::ClientAsked, T + 59), None);
        let send = watch.on(Ask::ClientAsked, T + 60);
        sent(&mut watch, send, 3, T + 60);
        let _ = watch.answered(3, T + 61);
        assert_eq!(watch.on(Ask::ClientAsked, T + 80), None, "asked 20 s ago");
        assert_eq!(watch.on(Ask::ClientAsked, T + 400), Some(SendQuota));
    }

    #[test]
    fn one_request_is_out_and_a_trigger_meanwhile_is_folded_into_it() {
        let mut watch = QuotaWatch::new(true);
        let send = watch.on(Ask::Greeted, T);
        sent(&mut watch, send, 1, T);
        assert!(watch.in_flight() && watch.awaits(1) && !watch.awaits(2));
        assert_eq!(watch.on(Ask::ClientAsked, T + 100), None);
        assert_eq!(watch.on(Ask::TurnEnded { began: watch.mark() }, T + 5), None);
        assert_eq!(watch.on(Ask::Greeted, T + 5), None);
        // An answer to another id frees nothing.
        let _ = watch.answered(9, T + 6);
        assert!(watch.in_flight());
    }

    #[test]
    fn a_request_unanswered_after_the_timeout_is_let_go() {
        let mut watch = QuotaWatch::new(true);
        let send = watch.on(Ask::Greeted, T);
        sent(&mut watch, send, 1, T);
        assert_eq!(watch.due(), Some(T + QUOTA_TIMEOUT));
        assert_eq!(watch.tick(T + 9), None);
        assert!(watch.in_flight());
        assert_eq!(watch.tick(T + 10), None);
        assert!(!watch.in_flight());
        assert_eq!(watch.due(), None);
        // Its late answer changes nothing of the watch.
        assert_eq!(watch.answered(1, T + 30), None);
    }
}
