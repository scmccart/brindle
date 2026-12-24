//! Which sheet an agent zone shows (OpenSpec change
//! `agents-ui-reference-gaps`, decisions 1 and 5): one at a time, an
//! attachment's, a tool call's, a relayed text's or a user message's, so two open sheets, or
//! a tool sheet on an attachment row, can't be represented (`types R1`).
//! What Previous and Next Tool Call open ([`step`]), and what a
//! background task's own sheet shows ([`task_sheet`]). A whole pure module
//! (`fcis R1`–`R3`): plain values in and out.

use std::time::Duration;

use crate::agent::tool;
use crate::agent::transcript::{BackgroundTask, Entry, EntryId};

/// The zone's sheet. Its entry is one of the shown conversation's
/// (OpenSpec change `agents-air-background-work`, decision 13).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ZoneSheet {
    #[default]
    Closed,
    /// User entry `entry`'s attachment `index` (gap G15).
    Attachment { entry: EntryId, index: usize },
    /// Tool call `entry`'s whole detail.
    Tool { entry: EntryId },
    /// Relayed text `entry`, whole.
    Relayed { entry: EntryId },
    /// User message `entry`, whole: what its bubble trims (OpenSpec change
    /// `agents-user-bubble-one-part`, decision 6).
    Message { entry: EntryId },
    /// Commentary `entry`, whole (OpenSpec change `agents-air-codex`,
    /// decision 4).
    Commentary { entry: EntryId },
    /// Compaction `entry`'s summary (OpenSpec change
    /// `agents-air-extensions`, decision 11).
    Compaction { entry: EntryId },
    /// Background task `id`'s own sheet, for a task with no tool call
    /// (OpenSpec change `agents-air-background-work`, decision 10): a task
    /// with one opens that call's [`ZoneSheet::Tool`] in its conversation.
    Task { id: String },
    /// The image view, on picture `index` of the sent-files entry `entry`
    /// (OpenSpec change `agents-sent-files`, decision 7). It is drawn over
    /// the zone and not as a sheet, and it is one of these so that never
    /// both are open.
    Image { entry: EntryId, index: usize },
}

impl ZoneSheet {
    /// The entry it shows, if open on one.
    pub fn entry(&self) -> Option<EntryId> {
        match self {
            Self::Closed | Self::Task { .. } => None,
            Self::Attachment { entry, .. }
            | Self::Image { entry, .. }
            | Self::Tool { entry }
            | Self::Relayed { entry }
            | Self::Message { entry }
            | Self::Commentary { entry }
            | Self::Compaction { entry } => Some(*entry),
        }
    }

    /// The sheet after the entries or the tasks changed: closed when its
    /// entry left the zone (a new conversation, a page dropped) or its task
    /// left the session, else as it was.
    pub fn kept(self, held: impl Fn(EntryId) -> bool, task_held: impl Fn(&str) -> bool) -> Self {
        match (&self, self.entry()) {
            (_, Some(entry)) if !held(entry) => Self::Closed,
            (Self::Task { id }, _) if !task_held(id) => Self::Closed,
            (_, Some(_) | None) => self,
        }
    }
}

/// What a task's own sheet shows (decision 10): its name as the title,
/// then its kind, state, description, summary and output file, each a
/// labelled line when it has one; and whether its footer offers Stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSheet {
    pub title: String,
    pub rows: Vec<(&'static str, String)>,
    pub stop: bool,
}

/// Whether Stop is offered for `task`: while it runs or is paused and the
/// agent said it can be stopped (decision 8).
pub fn can_stop(task: &BackgroundTask) -> bool {
    task.stoppable && task.state.is_live()
}

/// [`TaskSheet`] of `task`, which the conversation `owner` started (the
/// breadcrumb's `Main conversation` or a subagent's name), named first.
pub fn task_sheet(task: &BackgroundTask, owner: &str) -> TaskSheet {
    let mut rows = vec![
        ("Conversation", owner.to_string()),
        ("Kind", task.kind.name().to_string()),
        ("State", task.state.name().to_string()),
    ];
    let texts = [("Description", &task.description), ("Summary", &task.summary), ("Output", &task.output)];
    rows.extend(texts.into_iter().filter_map(|(label, text)| text.as_ref().map(|text| (label, text.clone()))));
    TaskSheet { title: task.name.clone(), rows, stop: can_stop(task) }
}

/// What the sheet of `task`'s own tool call says of the task under the
/// call's title (OpenSpec change `agents-breadcrumb-menus`): its kind, its
/// state, and the conversation `owner` that started it, as [`task_sheet`]
/// names it: `Shell, running, started by Explore`.
pub fn task_words(task: &BackgroundTask, owner: &str) -> String {
    let mut kind = task.kind.name().chars();
    let kind: String = kind.next().map(|first| first.to_uppercase().chain(kind).collect()).unwrap_or_default();
    format!("{kind}, {}, started by {owner}", task.state.name())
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
/// nothing to open. A call `messaged` says is drawn as a Messaged line has no
/// sheet to open (OpenSpec change `agents-subagent-spawn-line`, decision 7).
pub fn step(
    entries: &[(EntryId, Entry)],
    open: &ZoneSheet,
    direction: Direction,
    messaged: impl Fn(EntryId) -> bool,
) -> Option<EntryId> {
    let calls: Vec<EntryId> = entries
        .iter()
        .filter(|(id, entry)| matches!(entry, Entry::Tool { .. }) && tool::has_detail(entry) && !messaged(*id))
        .map(|(id, _)| *id)
        .collect();
    let current = match open {
        ZoneSheet::Tool { entry } => *entry,
        ZoneSheet::Closed
        | ZoneSheet::Attachment { .. }
        | ZoneSheet::Relayed { .. }
        | ZoneSheet::Message { .. }
        | ZoneSheet::Commentary { .. }
        | ZoneSheet::Compaction { .. }
        | ZoneSheet::Task { .. }
        | ZoneSheet::Image { .. } => {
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

/// The debug line logged once a user message's sheet is out (OpenSpec
/// change `agents-user-bubble-one-part`, decision 5): `took` is the time
/// from the press on `Show whole message` to the end of the first frame
/// that drew the sheet, in ms. The perf case `agent-user-paste` reads it.
pub fn opened_line(entry: EntryId, took: Duration) -> String {
    format!("agent sheet opened entry={entry} ms={:.1}", took.as_secs_f64() * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::{ToolItem, ToolKind, ToolStatus};

    #[test]
    fn the_opened_line_names_the_entry_and_the_milliseconds() {
        assert_eq!(opened_line(EntryId(1), Duration::from_micros(370_400)), "agent sheet opened entry=1 ms=370.4");
        assert_eq!(opened_line(EntryId(12), Duration::from_millis(5)), "agent sheet opened entry=12 ms=5.0");
    }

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

    /// `agents-subagent-spawn-line` decision 7: a call drawn as a Messaged
    /// line has no sheet, so Previous and Next Tool Call pass it over.
    #[test]
    fn a_call_drawn_as_a_messaged_line_is_no_stop() {
        let entries = entries();
        let messaged = |id: EntryId| id == EntryId(6);
        let open = |entry| ZoneSheet::Tool { entry: EntryId(entry) };
        assert_eq!(step(&entries, &ZoneSheet::Closed, Direction::Previous, messaged), Some(EntryId(4)));
        assert_eq!(step(&entries, &open(4), Direction::Next, messaged), Some(EntryId(4)), "stays at the last stop");
        assert_eq!(step(&entries, &open(2), Direction::Next, messaged), Some(EntryId(4)));
    }

    #[test]
    fn previous_opens_the_newest_call_with_a_detail_and_steps_back() {
        let entries = entries();
        assert_eq!(step(&entries, &ZoneSheet::Closed, Direction::Previous, |_| false), Some(EntryId(6)));
        assert_eq!(step(&entries, &ZoneSheet::Closed, Direction::Next, |_| false), None);
        let relayed = ZoneSheet::Relayed { entry: EntryId(5) };
        assert_eq!(step(&entries, &relayed, Direction::Previous, |_| false), Some(EntryId(6)), "another sheet: as closed");
        let open = |entry| ZoneSheet::Tool { entry: EntryId(entry) };
        assert_eq!(step(&entries, &open(6), Direction::Previous, |_| false), Some(EntryId(4)), "a call with nothing passed over");
        assert_eq!(step(&entries, &open(4), Direction::Previous, |_| false), Some(EntryId(2)));
        assert_eq!(step(&entries, &open(2), Direction::Previous, |_| false), Some(EntryId(2)), "stays at the first");
        assert_eq!(step(&entries, &open(2), Direction::Next, |_| false), Some(EntryId(4)));
        assert_eq!(step(&entries, &open(6), Direction::Next, |_| false), Some(EntryId(6)), "stays at the last");
        assert_eq!(step(&[], &ZoneSheet::Closed, Direction::Previous, |_| false), None);
        let task = ZoneSheet::Task { id: "ping".into() };
        assert_eq!(step(&entries, &task, Direction::Previous, |_| false), Some(EntryId(6)), "a task's sheet: as closed");
    }

    /// `sheet.kept(held)` with every task held.
    fn kept(sheet: &ZoneSheet, held: impl Fn(EntryId) -> bool) -> ZoneSheet {
        sheet.clone().kept(held, |_| true)
    }

    #[test]
    fn a_sheet_closes_when_its_entry_leaves() {
        let open = ZoneSheet::Tool { entry: EntryId(4) };
        assert_eq!(kept(&open, |id| id == EntryId(4)), open);
        assert_eq!(kept(&open, |_| false), ZoneSheet::Closed);
        let attachment = ZoneSheet::Attachment { entry: EntryId(1), index: 2 };
        assert_eq!(kept(&attachment, |_| false), ZoneSheet::Closed);
        assert_eq!(kept(&ZoneSheet::Closed, |_| false), ZoneSheet::Closed);
        assert_eq!(attachment.entry(), Some(EntryId(1)));
    }

    /// `agents-air-background-work` 5.4 (decision 10): a task's sheet
    /// closes when its task leaves the session, whatever the entries.
    #[test]
    fn a_tasks_sheet_closes_when_its_task_leaves() {
        let open = ZoneSheet::Task { id: "ping".into() };
        assert_eq!(open.entry(), None);
        assert_eq!(open.clone().kept(|_| false, |id| id == "ping"), open);
        assert_eq!(open.clone().kept(|_| true, |_| false), ZoneSheet::Closed);
        let tool = ZoneSheet::Tool { entry: EntryId(4) };
        assert_eq!(tool.clone().kept(|_| true, |_| false), tool, "a tool sheet follows its entry alone");
    }

    /// The task's sheet: its name, then each field it has, and Stop while it
    /// runs or is paused and can be stopped.
    #[test]
    fn a_tasks_sheet_shows_its_fields_and_stop() {
        use crate::agent::transcript::{TaskKind, TaskState};
        let mut task = BackgroundTask {
            id: "w1".into(),
            thread: None,
            name: "nightly".into(),
            kind: TaskKind::Workflow,
            description: Some("Runs the checks".into()),
            summary: None,
            output: Some("/tmp/w1.out".into()),
            call: None,
            state: TaskState::Running,
            stoppable: true,
        };
        assert_eq!(task_words(&task, "Explore"), "Workflow, running, started by Explore", "in its call's sheet");
        let sheet = task_sheet(&task, "Explore");
        assert_eq!(sheet.title, "nightly");
        let rows = |sheet: &TaskSheet| sheet.rows.iter().map(|(label, text)| format!("{label}: {text}")).collect::<Vec<_>>();
        assert_eq!(
            rows(&sheet),
            ["Conversation: Explore", "Kind: workflow", "State: running", "Description: Runs the checks", "Output: /tmp/w1.out"]
        );
        assert!(sheet.stop);
        task.state = TaskState::Paused;
        assert!(task_sheet(&task, "Explore").stop, "paused");
        task.stoppable = false;
        assert!(!task_sheet(&task, "Explore").stop, "the agent can't stop it");
        task.stoppable = true;
        task.state = TaskState::Completed;
        task.summary = Some("done".into());
        let sheet = task_sheet(&task, "Explore");
        assert!(!sheet.stop, "ended");
        assert!(rows(&sheet).contains(&"Summary: done".to_string()));
    }

    /// `agents-air-extensions` 4.5: a compaction's sheet closes when its
    /// entry leaves the zone, and steps like any sheet that isn't a tool
    /// call's.
    #[test]
    fn a_compactions_sheet_closes_when_its_entry_leaves() {
        let open = ZoneSheet::Compaction { entry: EntryId(5) };
        assert_eq!(open.entry(), Some(EntryId(5)));
        assert_eq!(kept(&open, |id| id == EntryId(5)), open);
        assert_eq!(kept(&open, |_| false), ZoneSheet::Closed);
        let entries = entries();
        assert_eq!(step(&entries, &open, Direction::Previous, |_| false), Some(EntryId(6)), "as closed");
        assert_eq!(step(&entries, &open, Direction::Next, |_| false), None);
    }

    /// `agents-user-bubble-one-part` 1.5: a message's sheet closes when its
    /// entry leaves, and steps as closed.
    #[test]
    fn a_messages_sheet_closes_when_its_entry_leaves() {
        let open = ZoneSheet::Message { entry: EntryId(1) };
        assert_eq!(open.entry(), Some(EntryId(1)));
        assert_eq!(kept(&open, |id| id == EntryId(1)), open);
        assert_eq!(kept(&open, |_| false), ZoneSheet::Closed);
        let entries = entries();
        assert_eq!(step(&entries, &open, Direction::Previous, |_| false), Some(EntryId(6)), "as closed");
        assert_eq!(step(&entries, &open, Direction::Next, |_| false), None);
    }

    /// `agents-sent-files` 3.3: the image view is one of the zone's sheets,
    /// so that one opens in place of the other; it closes when its entry
    /// leaves, and steps as closed.
    #[test]
    fn the_image_view_closes_when_its_entry_leaves() {
        let open = ZoneSheet::Image { entry: EntryId(5), index: 1 };
        assert_eq!(open.entry(), Some(EntryId(5)));
        assert_eq!(kept(&open, |id| id == EntryId(5)), open);
        assert_eq!(kept(&open, |_| false), ZoneSheet::Closed);
        let entries = entries();
        assert_eq!(step(&entries, &open, Direction::Previous, |_| false), Some(EntryId(6)), "as closed");
        assert_eq!(step(&entries, &open, Direction::Next, |_| false), None);
    }

    /// `agents-air-codex` 3.2: a commentary's sheet closes when its entry
    /// leaves, and steps as closed.
    #[test]
    fn a_commentarys_sheet_closes_when_its_entry_leaves() {
        let open = ZoneSheet::Commentary { entry: EntryId(5) };
        assert_eq!(open.entry(), Some(EntryId(5)));
        assert_eq!(kept(&open, |id| id == EntryId(5)), open);
        assert_eq!(kept(&open, |_| false), ZoneSheet::Closed);
        let entries = entries();
        assert_eq!(step(&entries, &open, Direction::Previous, |_| false), Some(EntryId(6)), "as closed");
    }
}
