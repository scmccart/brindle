//! Which sheet an agent zone shows (OpenSpec change
//! `agents-ui-reference-gaps`, decisions 1 and 5): one at a time, an
//! attachment's, a tool call's or a relayed text's, so two open sheets, or
//! a tool sheet on an attachment row, can't be represented (`types R1`).
//! What Previous and Next Tool Call open ([`step`]). A whole pure module
//! (`fcis R1`–`R3`): plain values in and out.

use crate::agent::tool;
use crate::agent::transcript::{Entry, EntryId};

/// The zone's sheet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ZoneSheet {
    #[default]
    Closed,
    /// User entry `entry`'s attachment `index` (gap G15).
    Attachment { entry: EntryId, index: usize },
    /// Tool call `entry`'s whole detail.
    Tool { entry: EntryId },
    /// Relayed text `entry`, whole.
    Relayed { entry: EntryId },
    /// Commentary `entry`, whole (OpenSpec change `agents-air-codex`,
    /// decision 4).
    Commentary { entry: EntryId },
    /// Compaction `entry`'s summary (OpenSpec change
    /// `agents-air-extensions`, decision 11).
    Compaction { entry: EntryId },
}

impl ZoneSheet {
    /// The entry it shows, if open.
    pub fn entry(self) -> Option<EntryId> {
        match self {
            Self::Closed => None,
            Self::Attachment { entry, .. }
            | Self::Tool { entry }
            | Self::Relayed { entry }
            | Self::Commentary { entry }
            | Self::Compaction { entry } => Some(entry),
        }
    }

    /// The sheet after the entries changed: closed when its entry left the
    /// zone (a new conversation, a page dropped), else as it was.
    pub fn kept(self, held: impl Fn(EntryId) -> bool) -> Self {
        match self.entry() {
            Some(entry) if !held(entry) => Self::Closed,
            Some(_) | None => self,
        }
    }
}

/// Which way Previous and Next Tool Call step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Previous,
    Next,
}

/// The tool call Previous or Next Tool Call opens, among the calls of
/// `entries` (in id order) that have something to show: with no tool sheet
/// open, Previous opens the newest and Next nothing; with one open, the
/// call before or after it, staying put at either end. `None` when there is
/// nothing to open.
pub fn step(entries: &[(EntryId, Entry)], open: ZoneSheet, direction: Direction) -> Option<EntryId> {
    let calls: Vec<EntryId> = entries
        .iter()
        .filter(|(_, entry)| matches!(entry, Entry::Tool { .. }) && tool::has_detail(entry))
        .map(|(id, _)| *id)
        .collect();
    let current = match open {
        ZoneSheet::Tool { entry } => entry,
        ZoneSheet::Closed
        | ZoneSheet::Attachment { .. }
        | ZoneSheet::Relayed { .. }
        | ZoneSheet::Commentary { .. }
        | ZoneSheet::Compaction { .. } => {
            return match direction {
                Direction::Previous => calls.last().copied(),
                Direction::Next => None,
            };
        }
    };
    let at = calls.partition_point(|id| *id < current);
    match direction {
        Direction::Previous => calls[..at].last().copied().or(Some(current)),
        Direction::Next => calls.iter().find(|id| **id > current).copied().or(Some(current)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::{ToolItem, ToolKind, ToolStatus};

    fn call(detail: bool) -> Entry {
        let content = if detail { vec![ToolItem::Text { text: "x".into(), cut: false }] } else { Vec::new() };
        let Entry::Tool { call, title, kind, status, .. } =
            Entry::tool("c".into(), "Read".into(), ToolKind::Read, ToolStatus::Completed)
        else {
            unreachable!()
        };
        Entry::Tool {
            call,
            title,
            kind,
            status,
            content,
            more: 0,
            locations: Vec::new(),
            input: None,
            result: None,
            hint: None,
            backgrounded: false,
        }
    }

    fn entries() -> Vec<(EntryId, Entry)> {
        vec![
            (EntryId(1), Entry::user("hi")),
            (EntryId(2), call(true)),
            (EntryId(3), call(false)),
            (EntryId(4), call(true)),
            (EntryId(5), Entry::agent("ok")),
            (EntryId(6), call(true)),
        ]
    }

    #[test]
    fn previous_opens_the_newest_call_with_a_detail_and_steps_back() {
        let entries = entries();
        assert_eq!(step(&entries, ZoneSheet::Closed, Direction::Previous), Some(EntryId(6)));
        assert_eq!(step(&entries, ZoneSheet::Closed, Direction::Next), None);
        let relayed = ZoneSheet::Relayed { entry: EntryId(5) };
        assert_eq!(step(&entries, relayed, Direction::Previous), Some(EntryId(6)), "another sheet: as closed");
        let open = |entry| ZoneSheet::Tool { entry: EntryId(entry) };
        assert_eq!(step(&entries, open(6), Direction::Previous), Some(EntryId(4)), "a call with nothing passed over");
        assert_eq!(step(&entries, open(4), Direction::Previous), Some(EntryId(2)));
        assert_eq!(step(&entries, open(2), Direction::Previous), Some(EntryId(2)), "stays at the first");
        assert_eq!(step(&entries, open(2), Direction::Next), Some(EntryId(4)));
        assert_eq!(step(&entries, open(6), Direction::Next), Some(EntryId(6)), "stays at the last");
        assert_eq!(step(&[], ZoneSheet::Closed, Direction::Previous), None);
    }

    #[test]
    fn a_sheet_closes_when_its_entry_leaves() {
        let open = ZoneSheet::Tool { entry: EntryId(4) };
        assert_eq!(open.kept(|id| id == EntryId(4)), open);
        assert_eq!(open.kept(|_| false), ZoneSheet::Closed);
        let attachment = ZoneSheet::Attachment { entry: EntryId(1), index: 2 };
        assert_eq!(attachment.kept(|_| false), ZoneSheet::Closed);
        assert_eq!(ZoneSheet::Closed.kept(|_| false), ZoneSheet::Closed);
        assert_eq!(attachment.entry(), Some(EntryId(1)));
    }

    /// `agents-air-extensions` 4.5: a compaction's sheet closes when its
    /// entry leaves the zone, and steps like any sheet that isn't a tool
    /// call's.
    #[test]
    fn a_compactions_sheet_closes_when_its_entry_leaves() {
        let open = ZoneSheet::Compaction { entry: EntryId(5) };
        assert_eq!(open.entry(), Some(EntryId(5)));
        assert_eq!(open.kept(|id| id == EntryId(5)), open);
        assert_eq!(open.kept(|_| false), ZoneSheet::Closed);
        let entries = entries();
        assert_eq!(step(&entries, open, Direction::Previous), Some(EntryId(6)), "as closed");
        assert_eq!(step(&entries, open, Direction::Next), None);
    }

    /// `agents-air-codex` 3.2: a commentary's sheet closes when its entry
    /// leaves, and steps as closed.
    #[test]
    fn a_commentarys_sheet_closes_when_its_entry_leaves() {
        let open = ZoneSheet::Commentary { entry: EntryId(5) };
        assert_eq!(open.entry(), Some(EntryId(5)));
        assert_eq!(open.kept(|id| id == EntryId(5)), open);
        assert_eq!(open.kept(|_| false), ZoneSheet::Closed);
        let entries = entries();
        assert_eq!(step(&entries, open, Direction::Previous), Some(EntryId(6)), "as closed");
    }
}
