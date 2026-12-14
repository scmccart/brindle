//! The background-work menu at the end of an agent zone's breadcrumb row
//! (OpenSpec change `agents-air-background-work`, decision 9): one
//! dropdown, a group for the conversations (the main one and each
//! subagent) and one for the background tasks, each conversation that
//! waits on the person marked, and the trigger saying what runs. No item
//! stops all background work (the user's answer to open question 5).
//!
//! A whole pure module (`fcis R1`–`R3`): plain values in and out.

use brindle_ui::{ItemKey, MenuEntry, MenuItem};

use crate::agent::transcript::{BackgroundTask, Child, ChildEnd, ChildState, TaskKind, TaskState, ThreadId};

use super::children::{Shown, depth, waits};

/// The mark of a conversation that waits on the person (G21's slot).
pub const WAITING_MARK: &str = "Waiting for approval";

/// The main conversation's row in the menu, and the trail's first crumb in
/// a zone with no directory.
pub const MAIN_CONVERSATION: &str = "Main conversation";

/// The trigger's words when nothing runs or waits.
pub const NOTHING_RUNS: &str = "Background work";

/// What choosing a menu item does: show a conversation, or open a task's
/// sheet (decision 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackgroundChoice {
    Conversation(Shown),
    Task(String),
}

impl BackgroundChoice {
    /// The item's key, which a menu's selection names it by.
    pub fn key(&self) -> ItemKey {
        match self {
            Self::Conversation(Shown::Main) => ItemKey::new("main"),
            Self::Conversation(Shown::Child(thread)) => ItemKey::new(format!("thread:{}", thread.0)),
            Self::Task(id) => ItemKey::new(format!("task:{id}")),
        }
    }

    /// The choice a menu item's key names, if it names one.
    pub fn of_key(key: &ItemKey) -> Option<Self> {
        let key = key.as_str();
        if key == "main" {
            return Some(Self::Conversation(Shown::Main));
        }
        if let Some(thread) = key.strip_prefix("thread:") {
            return thread.parse().ok().map(|thread| Self::Conversation(Shown::Child(ThreadId(thread))));
        }
        key.strip_prefix("task:").map(|id| Self::Task(id.to_string()))
    }
}

/// One row of the menu, and how deep it sits: a subagent one more than the
/// subagent it was started under; everything else 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundRow {
    pub entry: MenuEntry,
    pub depth: usize,
}

/// A subagent's state, as its row says it.
fn child_state_word(state: &ChildState) -> &str {
    match state {
        ChildState::Running => "running",
        ChildState::Blocked => "waiting",
        ChildState::Ended { end } => match end {
            ChildEnd::Completed => "completed",
            ChildEnd::Failed => "failed",
            ChildEnd::Cancelled => "cancelled",
            ChildEnd::Disconnected => "disconnected",
            ChildEnd::Other { name } => name,
        },
    }
}

/// Whether the menu lists `task`: every task but the agent's own turn,
/// which drives the working row instead (decision 7).
pub fn listed(task: &BackgroundTask) -> bool {
    match task.kind {
        TaskKind::Turn => false,
        TaskKind::Shell | TaskKind::Workflow | TaskKind::Monitor | TaskKind::Task | TaskKind::Other { .. } => true,
    }
}

/// The menu (decision 9): under `Conversations`, the main conversation and
/// each subagent in the order they started, the shown one checked, a
/// nested one's parent named; under `Background tasks`, each task but the
/// agent's own turn, its state and kind, then its summary or description.
/// A conversation not shown that holds a pending permission request is
/// marked `Waiting for approval` (`main_waits` for the main one). A group
/// with nothing in it isn't drawn, nor the conversations with no subagent.
pub fn background_menu(children: &[Child], tasks: &[BackgroundTask], shown: Shown, main_waits: bool) -> Vec<BackgroundRow> {
    let mut rows = Vec::new();
    let row = |entry| BackgroundRow { entry, depth: 0 };
    if !children.is_empty() {
        rows.push(row(MenuEntry::Label("Conversations".into())));
        let mut main =
            MenuItem::new(MAIN_CONVERSATION).key(BackgroundChoice::Conversation(Shown::Main).key()).checked(shown == Shown::Main);
        if main_waits && shown != Shown::Main {
            main = main.mark(WAITING_MARK);
        }
        rows.push(row(MenuEntry::Item(main)));
        for child in children {
            let own = Shown::Child(child.thread);
            let mut description = child_state_word(&child.state).to_string();
            if let Some(parent) = child.parent.and_then(|parent| children.iter().find(|other| other.thread == parent)) {
                description.push_str(&format!(" · from {}", parent.name));
            }
            let mut item = MenuItem::new(child.name.clone())
                .key(BackgroundChoice::Conversation(own).key())
                .description(description)
                .checked(shown == own);
            if waits(child) && shown != own {
                item = item.mark(WAITING_MARK);
            }
            rows.push(BackgroundRow { entry: MenuEntry::Item(item), depth: depth(children, child.thread) });
        }
    }
    let listed: Vec<&BackgroundTask> = tasks.iter().filter(|task| listed(task)).collect();
    if !listed.is_empty() {
        if !rows.is_empty() {
            rows.push(row(MenuEntry::Separator));
        }
        rows.push(row(MenuEntry::Label("Background tasks".into())));
        for task in listed {
            let mut description = format!("{} · {}", task.state.name(), task.kind.name());
            if let Some(more) = task.summary.as_ref().or(task.description.as_ref()).filter(|more| !more.trim().is_empty()) {
                description.push_str(&format!(" · {more}"));
            }
            let item = MenuItem::new(task.name.clone()).key(BackgroundChoice::Task(task.id.clone()).key()).description(description);
            rows.push(row(MenuEntry::Item(item)));
        }
    }
    rows
}

/// `N thing` or `N things`.
fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// The menu's trigger (decision 9), or `None` while the session holds no
/// subagent and no task but the agent's own turn, when the row has no
/// menu: first how many conversations not shown wait on the person (`1
/// waiting for approval`); else what runs (`2 subagents running`, `1 task
/// running`, `1 subagent, 2 tasks running`); else `Background work`.
pub fn background_trigger(children: &[Child], tasks: &[BackgroundTask], shown: Shown, main_waits: bool) -> Option<String> {
    let listed: Vec<&BackgroundTask> = tasks.iter().filter(|task| listed(task)).collect();
    if children.is_empty() && listed.is_empty() {
        return None;
    }
    let waiting = usize::from(main_waits && shown != Shown::Main)
        + children.iter().filter(|child| waits(child) && shown != Shown::Child(child.thread)).count();
    if waiting > 0 {
        return Some(format!("{waiting} waiting for approval"));
    }
    let subagents = children.iter().filter(|child| child.state.is_live()).count();
    let running = listed.iter().filter(|task| task.state == TaskState::Running).count();
    Some(match (subagents, running) {
        (0, 0) => NOTHING_RUNS.to_string(),
        (subagents, 0) => format!("{} running", counted(subagents, "subagent", "subagents")),
        (0, running) => format!("{} running", counted(running, "task", "tasks")),
        (subagents, running) => {
            format!("{}, {} running", counted(subagents, "subagent", "subagents"), counted(running, "task", "tasks"))
        }
    })
}

/// The Stop Background Task… palette's title (decision 10).
pub const STOP_TASK_PALETTE_TITLE: &str = "Stop a background task…";

/// A row of the Stop Background Task… palette: the task's id, its name,
/// and its state and kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopTaskRow {
    pub id: String,
    pub label: String,
    pub detail: String,
}

/// The Stop Background Task… palette's rows: one per task in `stoppable`,
/// in their order.
pub fn stop_task_rows(stoppable: &[&BackgroundTask]) -> Vec<StopTaskRow> {
    stoppable
        .iter()
        .map(|task| StopTaskRow {
            id: task.id.clone(),
            label: task.name.clone(),
            detail: format!("{} · {}", task.state.name(), task.kind.name()),
        })
        .collect()
}

/// Which of the background-work commands the command palette lists now
/// (decisions 8, 12 and 13): Back to Main Conversation while a subagent is
/// shown, Next and Previous Subagent while the session holds one, Stop
/// Background Task… while a task can be stopped, and each goal action the
/// goal takes now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BackgroundActions {
    pub back: bool,
    pub subagents: bool,
    pub stop_task: bool,
    pub pause_goal: bool,
    pub resume_goal: bool,
    pub clear_goal: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::ChildLog;

    /// The Stop Background Task… palette's rows: each stoppable task by
    /// name, its state and kind beside it, in the order given.
    #[test]
    fn the_stop_palette_lists_each_stoppable_task() {
        let shell = task("t1", TaskKind::Shell, TaskState::Running);
        let paused = BackgroundTask { name: "watch".into(), ..task("t2", TaskKind::Monitor, TaskState::Paused) };
        let rows = stop_task_rows(&[&shell, &paused]);
        assert_eq!(rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["t1", "t2"]);
        assert_eq!(rows[1].label, "watch");
        assert_eq!(rows[0].detail, format!("{} · {}", TaskState::Running.name(), TaskKind::Shell.name()));
        assert!(stop_task_rows(&[]).is_empty());
    }

    fn child(thread: u32, parent: Option<u32>, name: &str, state: ChildState) -> Child {
        Child {
            thread: ThreadId(thread),
            parent: parent.map(ThreadId),
            name: name.into(),
            task: String::new(),
            call: None,
            state,
            log: ChildLog::Kept,
        }
    }

    fn task(id: &str, kind: TaskKind, state: TaskState) -> BackgroundTask {
        BackgroundTask {
            id: id.into(),
            thread: None,
            name: id.into(),
            kind,
            description: None,
            summary: None,
            output: None,
            call: None,
            state,
            stoppable: true,
        }
    }

    /// Each row as a line: a label in brackets, a separator as `--`, an
    /// item's label, description, `*` when checked and its mark, indented
    /// by its depth.
    fn lines(rows: &[BackgroundRow]) -> Vec<String> {
        rows.iter()
            .map(|row| match &row.entry {
                MenuEntry::Label(label) => format!("[{label}]"),
                MenuEntry::Separator => "--".into(),
                MenuEntry::Item(item) => {
                    let mut line = format!("{}{}", "  ".repeat(row.depth), item.label);
                    if let Some(description) = &item.description {
                        line.push_str(&format!(" ({description})"));
                    }
                    if item.checked == Some(true) {
                        line.push_str(" *");
                    }
                    if let Some(mark) = &item.mark {
                        line.push_str(&format!(" !{mark}"));
                    }
                    line
                }
            })
            .collect()
    }

    /// The spec's two subagents: the main conversation checked, each
    /// subagent with its state, a nested one under its parent's name.
    #[test]
    fn the_conversations_group_lists_main_and_each_subagent_in_start_order() {
        let children = [
            child(1, None, "Explore", ChildState::Running),
            child(2, None, "Plan", ChildState::Ended { end: ChildEnd::Completed }),
            child(3, Some(1), "code-reviewer", ChildState::Running),
        ];
        assert_eq!(
            lines(&background_menu(&children, &[], Shown::Main, false)),
            [
                "[Conversations]",
                "Main conversation *",
                "Explore (running)",
                "Plan (completed)",
                "  code-reviewer (running · from Explore)",
            ]
        );
        let shown = lines(&background_menu(&children, &[], Shown::Child(ThreadId(3)), false));
        assert_eq!(shown[1], "Main conversation");
        assert_eq!(shown[4], "  code-reviewer (running · from Explore) *");
    }

    /// The tasks group: every task but the agent's own turn, its state and
    /// kind, then its summary or description; after a separator when
    /// conversations are listed too; and no item stops them all.
    #[test]
    fn the_tasks_group_lists_every_task_but_the_agents_turn() {
        let mut ping = task("ping", TaskKind::Shell, TaskState::Running);
        ping.description = Some("ping 127.0.0.1".into());
        let mut build = task("build", TaskKind::Other { name: "cron".into() }, TaskState::Stopped);
        build.summary = Some("stopped by user".into());
        let turn = task("autonomous-turn-1", TaskKind::Turn, TaskState::Running);
        let tasks = [ping, turn, build];
        assert_eq!(
            lines(&background_menu(&[], &tasks, Shown::Main, false)),
            ["[Background tasks]", "ping (running · shell · ping 127.0.0.1)", "build (stopped · cron · stopped by user)"]
        );
        let children = [child(1, None, "Explore", ChildState::Running)];
        let both = lines(&background_menu(&children, &tasks, Shown::Main, false));
        assert_eq!(both[3..5], ["--".to_string(), "[Background tasks]".to_string()]);
        assert!(!both.iter().any(|line| line.contains("Stop")), "no stop of all background work: {both:?}");
        assert!(background_menu(&[], &[], Shown::Main, false).is_empty());
    }

    /// Attention: a conversation not shown that waits is marked; the shown
    /// one isn't, the main conversation included.
    #[test]
    fn a_waiting_conversation_not_shown_is_marked() {
        let children = [child(1, None, "Explore", ChildState::Blocked), child(2, None, "Plan", ChildState::Running)];
        let main = lines(&background_menu(&children, &[], Shown::Main, false));
        assert_eq!(main[2], "Explore (waiting) !Waiting for approval");
        let explore = lines(&background_menu(&children, &[], Shown::Child(ThreadId(1)), true));
        assert_eq!(explore[1], "Main conversation !Waiting for approval");
        assert_eq!(explore[2], "Explore (waiting) *", "the shown one isn't marked");
    }

    /// The trigger's words: waiting first, counted; else what runs; else
    /// `Background work`; and no menu without a subagent or a listed task.
    #[test]
    fn the_trigger_says_what_waits_first_then_what_runs() {
        let running = |thread, name| child(thread, None, name, ChildState::Running);
        let two = [running(1, "Explore"), running(2, "Plan")];
        assert_eq!(background_trigger(&two, &[], Shown::Main, false).as_deref(), Some("2 subagents running"));
        let shell = [task("ping", TaskKind::Shell, TaskState::Running)];
        assert_eq!(background_trigger(&[], &shell, Shown::Main, false).as_deref(), Some("1 task running"));
        let tasks = [task("a", TaskKind::Shell, TaskState::Running), task("b", TaskKind::Monitor, TaskState::Running)];
        assert_eq!(background_trigger(&two[..1], &tasks, Shown::Main, false).as_deref(), Some("1 subagent, 2 tasks running"));
        let ended = [child(1, None, "Explore", ChildState::Ended { end: ChildEnd::Completed })];
        let paused = [task("p", TaskKind::Shell, TaskState::Paused)];
        assert_eq!(background_trigger(&ended, &paused, Shown::Main, false).as_deref(), Some(NOTHING_RUNS));
        let turn = [task("autonomous-turn-1", TaskKind::Turn, TaskState::Running)];
        assert_eq!(background_trigger(&[], &turn, Shown::Main, true), None, "the agent's own turn isn't listed");
        assert_eq!(background_trigger(&[], &[], Shown::Main, false), None);

        // Attention comes first: the main conversation while a subagent
        // shows, and each waiting subagent not shown.
        let waiting = [child(1, None, "Explore", ChildState::Blocked), running(2, "Plan")];
        assert_eq!(background_trigger(&waiting, &[], Shown::Main, false).as_deref(), Some("1 waiting for approval"));
        assert_eq!(background_trigger(&waiting, &[], Shown::Child(ThreadId(2)), true).as_deref(), Some("2 waiting for approval"));
        assert_eq!(
            background_trigger(&waiting, &[], Shown::Child(ThreadId(1)), false).as_deref(),
            Some("2 subagents running"),
            "the shown subagent's request is in view"
        );
        assert_eq!(background_trigger(&waiting, &[], Shown::Main, true).as_deref(), Some("1 waiting for approval"), "main is shown");
    }

    /// Each choice's key names it again.
    #[test]
    fn a_choices_key_names_it_again() {
        let choices = [
            BackgroundChoice::Conversation(Shown::Main),
            BackgroundChoice::Conversation(Shown::Child(ThreadId(7))),
            BackgroundChoice::Task("task:with:colons".into()),
        ];
        for choice in choices {
            assert_eq!(BackgroundChoice::of_key(&choice.key()), Some(choice.clone()), "{choice:?}");
        }
        assert_eq!(BackgroundChoice::of_key(&ItemKey::new("thread:x")), None);
        assert_eq!(BackgroundChoice::of_key(&ItemKey::new("other")), None);
    }
}
