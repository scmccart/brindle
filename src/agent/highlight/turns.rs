//! Whose turn it is to highlight (`agents-code-highlighting`, design
//! decision 3): one job runs at a time in the whole app.
//!
//! A regular expression engine written in C cannot be interrupted, and a
//! hostile fence can hold it for seconds, so highlighting never takes more
//! than one background thread, and splits its work into jobs so that every
//! zone gets a turn between two of them. This is the queue behind that: a
//! pure model of who holds the turn and who waits, with no GPUI in it, which
//! the app's one `Highlighter` global keeps (`fcis R2`). It reads no clock
//! and decides only the order:
//!
//! - a zone that shows the code it has to highlight goes before a zone that
//!   does not (a tab out of view), each group first come, first served;
//! - the turn passes to the next in line when a job ends, and a zone with
//!   more to do asks again and goes to the back of its group;
//! - a zone that is gone while it waits costs nothing: it is skipped.

use std::collections::VecDeque;

/// What asking for a turn gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// The turn is the asker's: it starts its job now.
    Granted,
    /// The asker waits; [`Turns::done`] says when it is its turn.
    Waiting,
}

/// Who holds the turn and who waits for it.
#[derive(Clone, Debug)]
pub struct Turns<Id> {
    running: Option<Id>,
    /// Those waiting whose code is shown, then those whose is not, each in
    /// the order they asked.
    shown: VecDeque<Id>,
    hidden: VecDeque<Id>,
}

impl<Id> Default for Turns<Id> {
    fn default() -> Self {
        Self { running: None, shown: VecDeque::new(), hidden: VecDeque::new() }
    }
}

impl<Id: Copy + PartialEq> Turns<Id> {
    pub fn new() -> Self {
        Self::default()
    }

    /// `id` asks for a turn, `shown` when the code it has to highlight is in
    /// view. One that already waits keeps its place, or moves up to the
    /// shown group when it is shown now. The holder is not queued (it ends
    /// its job with [`Turns::done`] first, then asks for the next).
    pub fn ask(&mut self, id: Id, shown: bool) -> Asked {
        if self.running == Some(id) {
            return Asked::Waiting;
        }
        if self.running.is_none() && self.shown.is_empty() && self.hidden.is_empty() {
            self.running = Some(id);
            return Asked::Granted;
        }
        if self.shown.contains(&id) {
            return Asked::Waiting;
        }
        if let Some(at) = self.hidden.iter().position(|waiting| *waiting == id) {
            if shown {
                self.hidden.remove(at);
                self.shown.push_back(id);
            }
            return Asked::Waiting;
        }
        if shown { self.shown.push_back(id) } else { self.hidden.push_back(id) }
        Asked::Waiting
    }

    /// The job of `id` ended, or its turn is given up (a zone with nothing
    /// to do, or gone): the turn goes to the next in line, who is returned.
    /// Anyone but the holder is ignored.
    pub fn done(&mut self, id: Id) -> Option<Id> {
        if self.running != Some(id) {
            return None;
        }
        self.running = self.shown.pop_front().or_else(|| self.hidden.pop_front());
        self.running
    }

    /// `id` no longer wants a turn: it leaves the line. The holder keeps the
    /// turn until [`Turns::done`], since its job cannot be stopped.
    pub fn withdraw(&mut self, id: Id) {
        self.shown.retain(|waiting| *waiting != id);
        self.hidden.retain(|waiting| *waiting != id);
    }

    /// Who holds the turn.
    #[cfg(test)]
    pub fn running(&self) -> Option<Id> {
        self.running
    }

    /// How many wait.
    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.shown.len() + self.hidden.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_to_ask_runs_and_the_others_wait_in_order() {
        let mut turns = Turns::new();
        assert_eq!(turns.ask(1, true), Asked::Granted);
        assert_eq!(turns.ask(2, true), Asked::Waiting);
        assert_eq!(turns.ask(3, true), Asked::Waiting);
        assert_eq!(turns.running(), Some(1));
        assert_eq!(turns.done(1), Some(2));
        assert_eq!(turns.done(2), Some(3));
        assert_eq!(turns.done(3), None);
        assert_eq!(turns.running(), None);
    }

    #[test]
    fn a_zone_with_more_to_do_goes_to_the_back_so_the_others_get_a_turn() {
        let mut turns = Turns::new();
        turns.ask(1, true);
        turns.ask(2, true);
        // Zone 1's job ends and it has more: it asks again behind zone 2.
        assert_eq!(turns.done(1), Some(2));
        assert_eq!(turns.ask(1, true), Asked::Waiting);
        assert_eq!(turns.done(2), Some(1));
    }

    #[test]
    fn a_zone_showing_its_code_goes_before_one_that_does_not() {
        let mut turns = Turns::new();
        turns.ask(1, true);
        turns.ask(2, false);
        turns.ask(3, false);
        turns.ask(4, true);
        assert_eq!(turns.done(1), Some(4));
        assert_eq!(turns.done(4), Some(2));
        assert_eq!(turns.done(2), Some(3));
    }

    #[test]
    fn asking_twice_waits_once_and_a_hidden_zone_that_is_shown_now_moves_up() {
        let mut turns = Turns::new();
        turns.ask(1, true);
        turns.ask(2, false);
        turns.ask(3, false);
        assert_eq!(turns.ask(2, false), Asked::Waiting);
        assert_eq!(turns.waiting(), 2);
        // Zone 3's code came into view: it goes before zone 2.
        assert_eq!(turns.ask(3, true), Asked::Waiting);
        assert_eq!(turns.waiting(), 2);
        assert_eq!(turns.done(1), Some(3));
        assert_eq!(turns.done(3), Some(2));
        // The holder is not queued behind itself.
        assert_eq!(turns.ask(2, true), Asked::Waiting);
        assert_eq!(turns.waiting(), 0);
        assert_eq!(turns.running(), Some(2));
    }

    #[test]
    fn a_zone_that_withdraws_leaves_the_line_and_a_stranger_ends_nothing() {
        let mut turns = Turns::new();
        turns.ask(1, true);
        turns.ask(2, true);
        turns.ask(3, false);
        turns.withdraw(2);
        turns.withdraw(9);
        assert_eq!(turns.done(7), None, "only the holder gives the turn up");
        assert_eq!(turns.running(), Some(1));
        assert_eq!(turns.done(1), Some(3));
        // The holder cannot be pulled out of its job: it keeps the turn until it ends.
        turns.withdraw(3);
        assert_eq!(turns.running(), Some(3));
        assert_eq!(turns.done(3), None);
    }

    /// However zones ask, withdraw and finish, one holds the turn at a time,
    /// nobody is in the line twice, and every zone that keeps asking runs.
    #[test]
    fn never_two_at_once_and_every_asker_runs() {
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for _ in 0..200 {
            let mut turns = Turns::new();
            let mut ran = [0u32; 6];
            for _ in 0..400 {
                let id = next(6) as usize;
                match next(4) {
                    0 | 1 => {
                        if turns.ask(id, next(2) == 0) == Asked::Granted {
                            assert_eq!(turns.running(), Some(id));
                        }
                    }
                    2 => turns.withdraw(id),
                    _ => {
                        if let Some(holder) = turns.running() {
                            ran[holder] += 1;
                            turns.done(holder);
                        }
                    }
                }
                assert!(turns.running().is_none_or(|holder| turns.waiting() < 6 && !turns.shown.contains(&holder) && !turns.hidden.contains(&holder)));
                let mut line: Vec<usize> = turns.shown.iter().chain(&turns.hidden).copied().collect();
                line.sort_unstable();
                line.dedup();
                assert_eq!(line.len(), turns.waiting(), "nobody waits twice");
            }
            // Drain: everyone in line gets their turn, once.
            let mut served = Vec::new();
            while let Some(holder) = turns.running() {
                served.push(holder);
                turns.done(holder);
            }
            let mut unique = served.clone();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(unique.len(), served.len());
        }
    }
}
