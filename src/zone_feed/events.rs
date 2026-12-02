//! What bounds a zone's event channel (`process R9`): the gate every event
//! passes on its producer's thread before it is queued for the UI thread.
//!
//! - **Merged at the source:** `Wakeup`, title changes, foreground reports
//!   and clipboard writes need only their latest value, so each kind has at
//!   most one entry waiting (clipboard writes, one per selection). The
//!   producer puts the value in the gate's slot and queues a marker only
//!   when none is waiting; the consumer takes the slot's value when it
//!   reaches the marker.
//! - **Life events** (replay start and end, exit, loss, failure) are always
//!   queued, and counted.
//! - **Side events** (bells, notifications, status reports, replies to the
//!   program's queries) are counted against [`EVENT_MARKS`]: from the high
//!   mark until the count falls under the low one they are dropped, and the
//!   consumer is told once how many went and whether a status report was
//!   among them ([`Recovered`]).
//! - **Ignored events** are never queued: the consumer has nothing to do
//!   with them.
//!
//! Output itself is never queued: it goes straight into the grid or shared
//! fold, and only the wakeup or changed marker that announces it passes
//! here.

use alacritty_terminal::term::ClipboardType;

use crate::queue_marks::QueueMarks;

/// The marks on a zone's waiting life and side events. The consumer takes
/// up to 1024 a chunk, so 2048 means the UI thread is more than two chunks
/// behind, and 512 lets the next update clear the state.
pub const EVENT_MARKS: QueueMarks = QueueMarks::new(2048, 512);

/// What an event is to the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Only its latest value counts; at most one waits.
    Merged(Merge),
    /// Always queued.
    Life,
    /// Dropped past the high mark; `status` for a status report, whose loss
    /// leaves the tab's records stale.
    Side { status: bool },
    /// Never queued.
    Ignored,
}

/// The events merged at the source, each with one waiting entry at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Merge {
    Wakeup,
    /// The title, or its reset; one slot for both.
    Title,
    /// A remote host's report of another foreground program.
    Foreground,
    /// A clipboard write, one slot per selection.
    Clipboard(ClipboardType),
}

/// What the producer does with an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admit {
    /// Send it (for a merged kind, its marker).
    Queue,
    /// An entry of its kind is waiting already; its slot has the value.
    Merged,
    /// Past the high mark: send nothing.
    Dropped,
    /// Nothing waits for it: send nothing.
    Ignored,
}

/// Side events were dropped, and the queue is back under its low mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recovered {
    pub dropped: u64,
    /// A status, progress or context report, or a pointer shape op, was
    /// among them.
    pub statuses: bool,
}

/// The gate's state: how many counted events wait, whether that is over
/// the marks, what was dropped, which merged kinds wait, and their values.
#[derive(Debug, Default)]
pub struct EventGate {
    counted: usize,
    over: bool,
    dropped: u64,
    dropped_status: bool,
    waiting: Waiting,
    /// The latest title: `Some(None)` is a reset, `None` nothing new.
    title: Option<Option<String>>,
    clipboard: Option<String>,
    selection: Option<String>,
}

/// Which merged kinds have an entry waiting.
#[derive(Debug, Default)]
struct Waiting {
    wakeup: bool,
    title: bool,
    foreground: bool,
    clipboard: bool,
    selection: bool,
}

impl Waiting {
    fn flag(&mut self, merge: Merge) -> &mut bool {
        match merge {
            Merge::Wakeup => &mut self.wakeup,
            Merge::Title => &mut self.title,
            Merge::Foreground => &mut self.foreground,
            Merge::Clipboard(ClipboardType::Clipboard) => &mut self.clipboard,
            Merge::Clipboard(ClipboardType::Selection) => &mut self.selection,
        }
    }
}

impl EventGate {
    /// Whether to queue an event of `kind`. A merged kind's value goes in
    /// its slot first ([`crate::terminal::events::pass`] does both for
    /// terminal events).
    pub fn admit(&mut self, kind: Kind) -> Admit {
        match kind {
            Kind::Merged(merge) => {
                let waiting = self.waiting.flag(merge);
                if *waiting {
                    Admit::Merged
                } else {
                    *waiting = true;
                    Admit::Queue
                }
            }
            Kind::Life => {
                self.counted += 1;
                Admit::Queue
            }
            Kind::Side { status } => {
                self.over = EVENT_MARKS.over(self.over, self.counted);
                if self.over {
                    self.dropped += 1;
                    self.dropped_status |= status;
                    Admit::Dropped
                } else {
                    self.counted += 1;
                    Admit::Queue
                }
            }
            Kind::Ignored => Admit::Ignored,
        }
    }

    /// The consumer took a chunk of events of these kinds: they no longer
    /// wait. Returns what was dropped the first time the queue is back under
    /// its low mark after drops.
    pub fn took(&mut self, kinds: impl IntoIterator<Item = Kind>) -> Option<Recovered> {
        for kind in kinds {
            match kind {
                Kind::Merged(merge) => *self.waiting.flag(merge) = false,
                Kind::Life | Kind::Side { .. } => self.counted = self.counted.saturating_sub(1),
                Kind::Ignored => {}
            }
        }
        self.over = EVENT_MARKS.over(self.over, self.counted);
        if self.over || self.dropped == 0 {
            return None;
        }
        let recovered = Recovered {
            dropped: self.dropped,
            statuses: self.dropped_status,
        };
        self.dropped = 0;
        self.dropped_status = false;
        Some(recovered)
    }

    /// A title change (`None`: reset to the default), for a
    /// `Merged(Title)` entry.
    pub fn put_title(&mut self, title: Option<String>) {
        self.title = Some(title);
    }

    /// The latest title change since the last take: `Some(None)` is a
    /// reset, `None` nothing new.
    pub fn take_title(&mut self) -> Option<Option<String>> {
        self.title.take()
    }

    /// A clipboard write to `ty`, for a `Merged(Clipboard(ty))` entry.
    pub fn put_clipboard(&mut self, ty: ClipboardType, text: String) {
        *self.clipboard_slot(ty) = Some(text);
    }

    /// The latest write to `ty` since the last take.
    pub fn take_clipboard(&mut self, ty: ClipboardType) -> Option<String> {
        self.clipboard_slot(ty).take()
    }

    fn clipboard_slot(&mut self, ty: ClipboardType) -> &mut Option<String> {
        match ty {
            ClipboardType::Clipboard => &mut self.clipboard,
            ClipboardType::Selection => &mut self.selection,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HIGH: usize = 2048;
    const LOW: usize = 512;
    const SIDE: Kind = Kind::Side { status: false };
    const STATUS: Kind = Kind::Side { status: true };

    /// A gate with `n` side events queued.
    fn with_side_events(n: usize) -> EventGate {
        let mut gate = EventGate::default();
        for _ in 0..n {
            assert_eq!(gate.admit(SIDE), Admit::Queue);
        }
        gate
    }

    #[test]
    fn one_entry_waits_per_merge_kind_and_the_latest_value_wins() {
        let mut gate = EventGate::default();
        let clipboard = Merge::Clipboard(ClipboardType::Clipboard);
        let selection = Merge::Clipboard(ClipboardType::Selection);
        for merge in [
            Merge::Wakeup,
            Merge::Title,
            Merge::Foreground,
            clipboard,
            selection,
        ] {
            assert_eq!(gate.admit(Kind::Merged(merge)), Admit::Queue, "{merge:?}");
            assert_eq!(gate.admit(Kind::Merged(merge)), Admit::Merged, "{merge:?}");
        }

        gate.put_title(Some("first".into()));
        gate.put_title(Some("second".into()));
        gate.put_clipboard(ClipboardType::Clipboard, "a".into());
        gate.put_clipboard(ClipboardType::Selection, "b".into());
        gate.put_clipboard(ClipboardType::Clipboard, "c".into());

        // The consumer reaches the markers.
        let markers = [
            Merge::Wakeup,
            Merge::Title,
            Merge::Foreground,
            clipboard,
            selection,
        ];
        assert_eq!(gate.took(markers.map(Kind::Merged)), None);
        assert_eq!(gate.take_title(), Some(Some("second".into())));
        assert_eq!(gate.take_title(), None, "taken");
        assert_eq!(
            gate.take_clipboard(ClipboardType::Clipboard).as_deref(),
            Some("c")
        );
        assert_eq!(
            gate.take_clipboard(ClipboardType::Selection).as_deref(),
            Some("b")
        );
        assert_eq!(gate.take_clipboard(ClipboardType::Clipboard), None, "taken");

        // Once taken, the next one queues again; a reset is a title of `None`.
        assert_eq!(gate.admit(Kind::Merged(Merge::Title)), Admit::Queue);
        gate.put_title(Some("third".into()));
        gate.put_title(None);
        assert_eq!(gate.took([Kind::Merged(Merge::Title)]), None);
        assert_eq!(gate.take_title(), Some(None));

        // Merged entries don't count against the marks.
        let mut gate = with_side_events(HIGH - 1);
        for _ in 0..10 {
            gate.admit(Kind::Merged(Merge::Wakeup));
        }
        assert_eq!(
            gate.admit(SIDE),
            Admit::Queue,
            "the last one under the high mark"
        );
    }

    #[test]
    fn life_events_are_queued_past_the_high_mark() {
        let mut gate = with_side_events(HIGH);
        assert_eq!(gate.admit(SIDE), Admit::Dropped);
        for _ in 0..HIGH {
            assert_eq!(gate.admit(Kind::Life), Admit::Queue);
        }
        // They count: taking every side event leaves the queue over.
        assert_eq!(gate.took(vec![SIDE; HIGH]), None);
        assert_eq!(gate.admit(SIDE), Admit::Dropped);
        assert_eq!(
            gate.took(vec![Kind::Life; HIGH]),
            Some(Recovered {
                dropped: 2,
                statuses: false
            })
        );
        assert_eq!(gate.admit(SIDE), Admit::Queue);
    }

    #[test]
    fn side_events_are_dropped_from_the_high_mark_until_under_the_low_mark() {
        let mut gate = with_side_events(HIGH - 1);
        assert_eq!(gate.admit(SIDE), Admit::Queue, "the high mark's own");
        assert_eq!(gate.admit(SIDE), Admit::Dropped);
        assert_eq!(gate.admit(STATUS), Admit::Dropped);

        // Down to the low mark: still over.
        assert_eq!(gate.took(vec![SIDE; HIGH - LOW]), None);
        assert_eq!(gate.admit(SIDE), Admit::Dropped);
        // Under it.
        assert!(gate.took([SIDE]).is_some());
        assert_eq!(gate.admit(SIDE), Admit::Queue);
        // And it takes the high mark again to drop.
        let mut gate = with_side_events(LOW);
        for _ in LOW..HIGH {
            assert_eq!(gate.admit(STATUS), Admit::Queue);
        }
        assert_eq!(gate.admit(STATUS), Admit::Dropped);
    }

    #[test]
    fn recovery_is_reported_once_with_the_count_and_whether_a_status_was_dropped() {
        let mut gate = with_side_events(HIGH);
        for _ in 0..3 {
            assert_eq!(gate.admit(SIDE), Admit::Dropped);
        }
        assert_eq!(gate.took(vec![SIDE; HIGH - LOW]), None, "still over");
        assert_eq!(
            gate.took([SIDE]),
            Some(Recovered {
                dropped: 3,
                statuses: false
            })
        );
        assert_eq!(gate.took([SIDE]), None, "reported once");

        // A status report among the dropped is noted.
        let mut gate = with_side_events(HIGH);
        assert_eq!(gate.admit(SIDE), Admit::Dropped);
        assert_eq!(gate.admit(STATUS), Admit::Dropped);
        assert_eq!(
            gate.took(vec![SIDE; HIGH]),
            Some(Recovered {
                dropped: 2,
                statuses: true
            })
        );

        // Going over with nothing dropped reports nothing.
        let mut gate = with_side_events(HIGH);
        assert_eq!(gate.took(vec![SIDE; HIGH]), None);
    }

    #[test]
    fn ignored_events_are_never_queued() {
        let mut gate = with_side_events(HIGH - 1);
        for _ in 0..HIGH {
            assert_eq!(gate.admit(Kind::Ignored), Admit::Ignored);
        }
        assert_eq!(gate.admit(SIDE), Admit::Queue, "ignored events don't count");
        assert_eq!(gate.admit(SIDE), Admit::Dropped);
    }
}
