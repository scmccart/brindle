//! Whose turn it is to highlight (`agents-code-highlighting`, design
//! decision 3): one job runs at a time in the whole app.
//!
//! A regular expression engine written in C cannot be interrupted inside a
//! line, and a zone may hold any number of hostile fences, each good for
//! seconds of it. So highlighting never takes more than one background
//! thread, and its work is split into jobs, with every other zone's turn
//! between two jobs of one. There is no limit on how many jobs a zone runs:
//! this line is what keeps a zone from holding up another. It is a pure
//! model of who holds the turn and who waits, with no GPUI in it, which the
//! app's one `Highlighter` global keeps (`fcis R2`). It reads no clock and
//! decides only the order:
//!
//! - a zone that shows the code it has to highlight goes before a zone that
//!   does not, each group first come, first served;
//! - but only once: a zone that does not show its code waits for one turn of
//!   each other zone at most, however much they have to do;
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
    hidden: VecDeque<Hidden<Id>>,
}

/// A zone waiting whose code is not shown.
#[derive(Clone, Debug)]
struct Hidden<Id> {
    id: Id,
    /// The zones that went ahead of it since it asked: none does twice.
    passed: Vec<Id>,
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
        if let Some(at) = self.hidden.iter().position(|waiting| waiting.id == id) {
            if shown {
                self.hidden.remove(at);
                self.shown.push_back(id);
            }
            return Asked::Waiting;
        }
        if shown { self.shown.push_back(id) } else { self.hidden.push_back(Hidden { id, passed: Vec::new() }) }
        Asked::Waiting
    }

    /// The job of `id` ended, or its turn is given up (a zone with nothing
    /// to do, or gone): the turn goes to the next in line, who is returned.
    /// Anyone but the holder is ignored.
    pub fn done(&mut self, id: Id) -> Option<Id> {
        if self.running != Some(id) {
            return None;
        }
        self.running = self.next();
        self.running
    }

    /// Who is next, taken out of the line: the first that shows its code,
    /// unless it already went ahead of the hidden zone that waits longest.
    fn next(&mut self) -> Option<Id> {
        let been = |zone: &Hidden<Id>| self.shown.front().is_none_or(|shown| zone.passed.contains(shown));
        if self.hidden.front().is_some_and(been) {
            return self.hidden.pop_front().map(|zone| zone.id);
        }
        let shown = self.shown.pop_front()?;
        for zone in self.hidden.iter_mut().filter(|zone| !zone.passed.contains(&shown)) {
            zone.passed.push(shown);
        }
        Some(shown)
    }

    /// `id` no longer wants a turn: it leaves the line. The holder keeps the
    /// turn until [`Turns::done`]: its job is out until it ends.
    pub fn withdraw(&mut self, id: Id) {
        self.shown.retain(|waiting| *waiting != id);
        self.hidden.retain(|waiting| waiting.id != id);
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

    /// Zones that always have more to do, `slow` of them in view, and one
    /// more, in view or not: how many turns of the others pass between its
    /// asking and its own.
    fn turns_before_its_own(slow: usize, in_view: bool) -> usize {
        let mut turns = Turns::new();
        for id in 0..slow {
            turns.ask(id, true);
        }
        // They have been at it for a while.
        for _ in 0..1_000 {
            let ran = turns.running().unwrap();
            turns.done(ran);
            turns.ask(ran, true);
        }
        turns.ask(slow, in_view);
        let mut passed = 0;
        while turns.running() != Some(slow) {
            let ran = turns.running().unwrap();
            turns.done(ran);
            turns.ask(ran, true);
            passed += 1;
            assert!(passed < 100, "it never runs");
        }
        passed
    }

    /// There is no limit on a zone's jobs, so the line is what keeps one from
    /// holding up another: a zone waits for the job that is out, and for at
    /// most one of each other zone's.
    #[test]
    fn a_zone_waits_for_one_turn_of_each_other_zone_at_most() {
        assert_eq!(turns_before_its_own(1, true), 1, "the job that is out");
        assert_eq!(turns_before_its_own(1, false), 1, "out of view, the same");
        assert_eq!(turns_before_its_own(8, true), 8);
        assert_eq!(turns_before_its_own(8, false), 9, "each goes ahead of it once, after the job that is out");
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
                assert!(turns.running().is_none_or(|holder| turns.waiting() < 6 && !turns.shown.contains(&holder) && !turns.hidden.iter().any(|zone| zone.id == holder)));
                let mut line: Vec<usize> = turns.shown.iter().copied().chain(turns.hidden.iter().map(|zone| zone.id)).collect();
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
