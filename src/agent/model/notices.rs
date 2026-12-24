//! Which of the server's notices a zone draws (OpenSpec change
//! `agents-transcript-verbosity`): a pure filter over a notice's level and
//! weight, the `[agent] transcript` setting and the zone's toggle. A hidden
//! notice stays in the log; only its blocks are left out.

use crate::config::Transcript;

use super::ChatModel;
use super::list::blocks::Splice;
use crate::agent::transcript::{Entry, EntryId, NoticeLevel, NoticeWeight};

/// The zone's own choice about notices its setting hides.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Details {
    /// Drawn as `[agent] transcript` says.
    #[default]
    AsSetting,
    /// Every notice drawn, whatever the setting.
    Shown,
}

impl Details {
    fn flipped(self) -> Self {
        match self {
            Self::AsSetting => Self::Shown,
            Self::Shown => Self::AsSetting,
        }
    }
}

/// Whether a notice of `level` and `weight` is drawn.
pub fn notice_shown(level: NoticeLevel, weight: NoticeWeight, transcript: Transcript, details: Details) -> bool {
    match details {
        Details::Shown => return true,
        Details::AsSetting => {}
    }
    match transcript {
        Transcript::Verbose => true,
        Transcript::Normal => match weight {
            NoticeWeight::Normal => true,
            NoticeWeight::Detail => false,
        },
        Transcript::Quiet => match weight {
            NoticeWeight::Detail => false,
            NoticeWeight::Normal => match level {
                NoticeLevel::Info => false,
                NoticeLevel::Warning | NoticeLevel::Error => true,
            },
        },
    }
}

impl ChatModel {
    /// Whether `entry` is a notice this zone leaves undrawn.
    pub(super) fn notice_hidden(&self, entry: &Entry) -> bool {
        notice_hidden(entry, self.transcript, self.details)
    }

    /// How many notices the zone holds and doesn't draw.
    pub fn notices_hidden(&self) -> usize {
        self.list.entries().iter().filter(|(_, entry)| self.notice_hidden(entry)).count()
    }

    /// The `[agent] transcript` setting from a config load: the notices it
    /// shows or hides are redrawn, the rest left as they are.
    pub fn set_transcript(&mut self, transcript: Transcript) -> Vec<Splice> {
        if self.transcript == transcript {
            return Vec::new();
        }
        let mut splices = self.draw(super::Due::All);
        self.transcript = transcript;
        splices.extend(self.redraw_notices());
        splices
    }

    /// `toggle_detail_notices`: draws every notice the setting hides, or
    /// hides them again.
    pub fn toggle_detail_notices(&mut self) -> Vec<Splice> {
        let mut splices = self.draw(super::Due::All);
        self.details = self.details.flipped();
        splices.extend(self.redraw_notices());
        splices
    }

    /// Redraws the notices whose blocks differ from what their entry gives
    /// now.
    fn redraw_notices(&mut self) -> Vec<Splice> {
        let ids: Vec<EntryId> = self
            .list
            .entries()
            .iter()
            .filter(|(_, entry)| matches!(entry, Entry::Notice { .. }))
            .map(|(id, _)| *id)
            .collect();
        let (list, context) = self.list_in_context();
        ids.into_iter().filter_map(|id| list.redraw(id, &context)).collect()
    }
}

/// Whether `entry` is a notice the zone doesn't draw, with `transcript`
/// set and the zone's toggle at `details`.
pub(super) fn notice_hidden(entry: &Entry, transcript: Transcript, details: Details) -> bool {
    match entry {
        Entry::Notice { level, weight, .. } => !notice_shown(*level, *weight, transcript, details),
        Entry::User { .. }
        | Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Tool { .. }
        | Entry::Permission { .. }
        | Entry::Question { .. }
        | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
        | Entry::Compaction { .. } => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::harness::*;
    use super::*;

    const LEVELS: [NoticeLevel; 3] = [NoticeLevel::Info, NoticeLevel::Warning, NoticeLevel::Error];

    /// The design's truth table, whole.
    #[test]
    fn the_filter_follows_the_truth_table() {
        for level in LEVELS {
            for details in [Details::AsSetting, Details::Shown] {
                let shown = |weight, transcript| notice_shown(level, weight, transcript, details);
                let toggled = details == Details::Shown;
                assert!(shown(NoticeWeight::Normal, Transcript::Verbose));
                assert!(shown(NoticeWeight::Detail, Transcript::Verbose));
                assert!(shown(NoticeWeight::Normal, Transcript::Normal));
                assert_eq!(shown(NoticeWeight::Detail, Transcript::Normal), toggled, "{level:?}");
                let quiet_normal = level != NoticeLevel::Info;
                assert_eq!(shown(NoticeWeight::Normal, Transcript::Quiet), quiet_normal || toggled, "{level:?}");
                assert_eq!(shown(NoticeWeight::Detail, Transcript::Quiet), toggled, "{level:?}");
            }
        }
    }

    fn notice(level: NoticeLevel, weight: NoticeWeight, text: &str) -> Entry {
        Entry::Notice { level, weight, text: text.into() }
    }

    fn zone_with_notices() -> Zone {
        let mut zone = Zone::new(None);
        zone.feed(&[
            added(1, user("go")),
            added(2, notice(NoticeLevel::Info, NoticeWeight::Normal, "Mode: Plan")),
            added(3, notice(NoticeLevel::Warning, NoticeWeight::Detail, "the agent offered 112 commands; 100 are kept")),
            added(4, notice(NoticeLevel::Warning, NoticeWeight::Normal, "a line was lost")),
        ]);
        zone
    }

    fn drawn_notices(zone: &Zone) -> Vec<EntryId> {
        use super::super::blocks::BlockBody;
        zone.model
            .blocks()
            .iter()
            .filter(|block| matches!(block.body, BlockBody::Notice { .. }))
            .map(|block| block.entry)
            .collect()
    }

    /// A zone at `normal` doesn't draw a detail notice; a toggle and a
    /// setting change splice it in and out, and leave other blocks be.
    #[test]
    fn a_toggle_and_a_setting_change_splice_notices_in_and_out() {
        let mut zone = zone_with_notices();
        assert_eq!(drawn_notices(&zone), [EntryId(2), EntryId(4)]);
        assert_eq!(zone.model.notices_hidden(), 1);

        let splices = zone.model.toggle_detail_notices();
        assert_eq!(splices.len(), 1, "{splices:?}");
        assert_eq!(drawn_notices(&zone), [EntryId(2), EntryId(3), EntryId(4)]);
        assert_eq!(zone.model.notices_hidden(), 0);
        assert!(!zone.model.toggle_detail_notices().is_empty());
        assert_eq!(drawn_notices(&zone), [EntryId(2), EntryId(4)]);

        let splices = zone.model.set_transcript(Transcript::Verbose);
        assert_eq!(splices.len(), 1);
        assert_eq!(drawn_notices(&zone), [EntryId(2), EntryId(3), EntryId(4)]);
        assert_eq!(zone.model.set_transcript(Transcript::Verbose), [], "no change, no splice");

        let splices = zone.model.set_transcript(Transcript::Quiet);
        assert_eq!(splices.len(), 2, "the info and the detail notice go: {splices:?}");
        assert_eq!(drawn_notices(&zone), [EntryId(4)]);
        assert_eq!(zone.model.notices_hidden(), 2);
    }

    /// A notice that arrives hidden draws no block, and a later toggle
    /// puts it where it sits in the log.
    #[test]
    fn a_hidden_notice_arriving_later_has_no_blocks_until_shown() {
        let mut zone = zone_with_notices();
        zone.feed(&[
            added(5, notice(NoticeLevel::Warning, NoticeWeight::Detail, "2 options are kept")),
            added(6, user("next")),
        ]);
        assert_eq!(drawn_notices(&zone), [EntryId(2), EntryId(4)]);
        zone.model.toggle_detail_notices();
        assert_eq!(drawn_notices(&zone), [EntryId(2), EntryId(3), EntryId(4), EntryId(5)]);
    }
}
