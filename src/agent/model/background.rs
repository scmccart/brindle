//! The conversation and tasks items of an agent zone's one dock line, and
//! their two menus (OpenSpec change `agents-breadcrumb-menus`, decisions 1
//! and 2): [`dock_line`] says what the line holds after the directory,
//! [`conversation_menu`] lists the conversations (the main one and each
//! subagent under its parent), [`tasks_menu`] the tasks under a heading per
//! owning conversation, each conversation that waits on the person marked.
//! Both hide what has ended behind a last `Show N finished` row (OpenSpec
//! change `agents-menus-hide-finished`).
//! No item stops all background work (the user's answer to open question 5
//! of `agents-air-background-work`).
//!
//! A whole pure module (`fcis R1`–`R3`): plain values in and out.

use brindle_ui::{ItemKey, MenuEntry, MenuItem};

use crate::agent::transcript::{Ask, BackgroundTask, Child, ChildEnd, ChildState, TaskKind, ThreadId};

use super::children::{Shown, tree, waits};

/// The mark of a conversation that waits on the person (G21's slot).
pub const WAITING_MARK: &str = "Waiting for approval";

/// The conversation item's words for the main conversation, and its row in
/// both menus.
pub const MAIN_CONVERSATION: &str = "Main conversation";

/// The conversation menu's heading over the subagents.
pub const SUBAGENTS: &str = "Subagents";

/// The badge on the conversation item while a request waits that the shown
/// conversation doesn't show (gap G26).
pub const WAITING_BADGE: &str = "waiting";

/// The tasks item's words when every task held has ended.
pub const TASKS: &str = "Tasks";

/// Whether a menu lists the rows that have ended: a menu opens with them
/// `Hidden`, and its last row sets it (`agents-menus-hide-finished`,
/// decision 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finished {
    Hidden,
    Shown,
}

/// The last row of a menu with finished rows hidden: `Show N finished`.
fn show_finished_words(hidden: usize) -> String {
    format!("Show {hidden} finished")
}

/// The last row of a menu that lists them.
pub const HIDE_FINISHED: &str = "Hide finished";

/// What choosing a menu item does: show a conversation, or open a task's
/// sheet (decision 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackgroundChoice {
    Conversation(Shown),
    Task(String),
    /// The last row of a menu: what it sets the list to.
    Finished(Finished),
}

impl BackgroundChoice {
    /// The item's key, which a menu's selection names it by.
    pub fn key(&self) -> ItemKey {
        match self {
            Self::Conversation(Shown::Main) => ItemKey::new("main"),
            Self::Conversation(Shown::Child(thread)) => ItemKey::new(format!("thread:{}", thread.0)),
            Self::Task(id) => ItemKey::new(format!("task:{id}")),
            Self::Finished(Finished::Shown) => ItemKey::new("finished:show"),
            Self::Finished(Finished::Hidden) => ItemKey::new("finished:hide"),
        }
    }

    /// The choice a menu item's key names, if it names one.
    pub fn of_key(key: &ItemKey) -> Option<Self> {
        let key = key.as_str();
        match key {
            "main" => return Some(Self::Conversation(Shown::Main)),
            "finished:show" => return Some(Self::Finished(Finished::Shown)),
            "finished:hide" => return Some(Self::Finished(Finished::Hidden)),
            _ => {}
        }
        if let Some(thread) = key.strip_prefix("thread:") {
            return thread.parse().ok().map(|thread| Self::Conversation(Shown::Child(ThreadId(thread))));
        }
        key.strip_prefix("task:").map(|id| Self::Task(id.to_string()))
    }
}

/// The conversation item of the dock's line (decision 1): always there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationItem {
    /// `Main conversation`, or the shown subagent's name.
    pub label: String,
    /// Whether it opens a menu: while the session holds a subagent.
    pub menu: bool,
    /// Whether a permission request is pending that the shown conversation
    /// doesn't show: the `waiting` badge (decision 4). With the main
    /// conversation shown it never is, since every request shows there.
    pub waiting: bool,
}

/// The tasks item of the dock's line (decision 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TasksItem {
    /// How many tasks run or are paused.
    pub running: usize,
    /// `1 task`, `2 tasks`, or `Tasks` when every held one has ended.
    pub words: String,
    /// The words in a narrow zone: `2`, and `Tasks` as it was.
    pub short: String,
}

/// What the dock's line holds after the directory and before the git
/// badges (decision 1), in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockLine {
    pub conversation: ConversationItem,
    /// None while the session has never had a task but the agent's own
    /// turn.
    pub tasks: Option<TasksItem>,
}

/// A part of the dock's line, in the order a person reads and tabs them
/// (OpenSpec change `agents-git-in-breadcrumb`, decision 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinePart {
    /// The zone's directory.
    Directory,
    /// The git badges, one hover card and one stop.
    Git,
    /// The conversation item.
    Conversation,
    /// The tasks item.
    Tasks,
}

/// The line's segments, left to right, each the parts it holds, a separator
/// between two segments: the first holds the directory and, after it, the
/// git badges, and is not there when neither is (so no separator comes
/// before the conversation); the conversation and the tasks follow, one
/// segment each. `directory` and `git` say whether each shows now.
pub fn line_segments(directory: bool, git: bool, tasks: bool) -> Vec<Vec<LinePart>> {
    let first: Vec<LinePart> = [(directory, LinePart::Directory), (git, LinePart::Git)]
        .into_iter()
        .filter_map(|(shown, part)| shown.then_some(part))
        .collect();
    let mut segments = Vec::new();
    if !first.is_empty() {
        segments.push(first);
    }
    segments.push(vec![LinePart::Conversation]);
    if tasks {
        segments.push(vec![LinePart::Tasks]);
    }
    segments
}

/// The parts that are keyboard stops, in the line's order: the git badges
/// while they show, the conversation item while it is a menu (`menu`), and
/// the tasks item while there is one. The directory is none.
pub fn line_stops(git: bool, menu: bool, tasks: bool) -> Vec<LinePart> {
    line_segments(false, git, tasks)
        .into_iter()
        .flatten()
        .filter(|part| match part {
            LinePart::Directory => false,
            LinePart::Git | LinePart::Tasks => true,
            LinePart::Conversation => menu,
        })
        .collect()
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

/// The subagents whose conversation holds a pending permission request: the
/// ones the server says are blocked, and the ones a request in the main
/// conversation names (decision 4), each once, in the order they are held.
pub fn waiting_threads(children: &[Child], asks: &[Ask]) -> Vec<ThreadId> {
    children.iter().filter(|child| waits(child) || asks.iter().any(|ask| ask.thread == child.thread)).map(|child| child.thread).collect()
}

/// `N task` or `N tasks`.
fn counted(count: usize) -> String {
    format!("{count} {}", if count == 1 { "task" } else { "tasks" })
}

/// What the dock's line holds after the directory (decision 1), `shown` the
/// conversation on screen, `main_waits` whether the main conversation holds
/// a pending request of its own, and `waiting` the subagents that do
/// ([`waiting_threads`]).
///
/// The conversation item always is: `Main conversation` or the shown
/// subagent's name, a menu while the session holds a subagent, badged while
/// a request waits that isn't on screen. The tasks item reads how many run
/// or are paused, or `Tasks` when none does, and is absent with no task but
/// the agent's own turn.
pub fn dock_line(
    children: &[Child],
    tasks: &[BackgroundTask],
    shown: Shown,
    main_waits: bool,
    waiting: &[ThreadId],
) -> DockLine {
    let label = match shown {
        Shown::Main => MAIN_CONVERSATION.to_string(),
        Shown::Child(thread) => {
            children.iter().find(|child| child.thread == thread).map_or_else(|| MAIN_CONVERSATION.to_string(), |child| child.name.clone())
        }
    };
    // With the main conversation on screen, every request shows there: a
    // subagent's as well.
    let elsewhere = match shown {
        Shown::Main => false,
        Shown::Child(shown) => main_waits || waiting.iter().any(|thread| *thread != shown),
    };
    let listed: Vec<&BackgroundTask> = tasks.iter().filter(|task| listed(task)).collect();
    let running = listed.iter().filter(|task| task.state.is_live()).count();
    let tasks = (!listed.is_empty()).then(|| match running {
        0 => TasksItem { running, words: TASKS.to_string(), short: TASKS.to_string() },
        running => TasksItem { running, words: counted(running), short: running.to_string() },
    });
    DockLine { conversation: ConversationItem { label, menu: !children.is_empty(), waiting: elsewhere }, tasks }
}

/// The key of the row that sets `Finished` in `entries`, if the menu has
/// one: where the highlight stays after it is chosen.
pub fn finished_key(entries: &[MenuEntry]) -> Option<ItemKey> {
    entries.iter().filter_map(MenuEntry::item).find(|item| item.keeps_open).map(|item| item.key.clone())
}

/// The last rows of a menu (`agents-menus-hide-finished`, decision 1): a
/// separator and `Show N finished` while `hidden` rows are, or `Hide
/// finished` while the list shows them (`folds`: some row would go), none
/// when there is nothing to show or hide. The item keeps the menu open
/// (gap G47). `rows` is what the menu holds before it: no separator over an
/// empty menu.
fn finished_rows(rows: &mut Vec<MenuEntry>, finished: Finished, hidden: usize, folds: bool) {
    let (words, to) = match finished {
        Finished::Hidden if hidden > 0 => (show_finished_words(hidden), Finished::Shown),
        Finished::Shown if folds => (HIDE_FINISHED.to_string(), Finished::Hidden),
        Finished::Hidden | Finished::Shown => return,
    };
    if !rows.is_empty() {
        rows.push(MenuEntry::Separator);
    }
    rows.push(MenuEntry::Item(MenuItem::new(words).key(BackgroundChoice::Finished(to).key()).keeps_open(true)));
}

/// Which of the subagents, in the tree's order, a menu lists while the
/// ended ones are hidden (decision 1): one that runs or waits, the one on
/// screen, and any with one of those under it, so the indentation still
/// has its parent.
fn listed_children(rows: &[(&Child, usize)], shown: Shown, waiting: &[ThreadId]) -> Vec<bool> {
    let kept: Vec<bool> = rows
        .iter()
        .map(|(child, _)| child.state.is_live() || shown == Shown::Child(child.thread) || waiting.contains(&child.thread))
        .collect();
    (0..rows.len())
        .map(|at| {
            // The subagents below a row follow it, one level deeper or more.
            let below = rows[at + 1..].iter().take_while(|(_, depth)| *depth > rows[at].1).count();
            kept[at..=at + below].iter().any(|kept| *kept)
        })
        .collect()
}

/// The conversation menu (decision 2): `Main conversation`, then under
/// `Subagents` each subagent below its parent in the order they started,
/// indented by depth, each with its state at the row's end, the shown one
/// checked. A conversation not shown that holds a pending request says
/// `Waiting for approval` there instead, so a row says one thing
/// (`main_waits` for the main one, `waiting` for the subagents). With
/// `finished` hidden, a subagent that ended is left out unless
/// [`listed_children`] keeps it, `Subagents` is drawn only over a row, and
/// the last row shows them.
pub fn conversation_menu(children: &[Child], shown: Shown, main_waits: bool, waiting: &[ThreadId], finished: Finished) -> Vec<MenuEntry> {
    let mut main = MenuItem::new(MAIN_CONVERSATION).key(BackgroundChoice::Conversation(Shown::Main).key()).checked(shown == Shown::Main);
    if main_waits && shown != Shown::Main {
        main = main.mark(WAITING_MARK);
    }
    let mut rows = vec![MenuEntry::Item(main)];
    let ordered = tree(children);
    let listed = listed_children(&ordered, shown, waiting);
    let hidden = listed.iter().filter(|listed| !**listed).count();
    let lists = |at: usize| match finished {
        Finished::Shown => true,
        Finished::Hidden => listed[at],
    };
    if (0..ordered.len()).any(lists) {
        rows.push(MenuEntry::Label(SUBAGENTS.into()));
    }
    for (_, (child, depth)) in ordered.into_iter().enumerate().filter(|(at, _)| lists(*at)) {
        let own = Shown::Child(child.thread);
        let state = if waiting.contains(&child.thread) && shown != own { WAITING_MARK } else { child_state_word(&child.state) };
        let item = MenuItem::new(child.name.clone())
            .key(BackgroundChoice::Conversation(own).key())
            .mark(state.to_string())
            .indent(depth)
            .checked(shown == own);
        rows.push(MenuEntry::Item(item));
    }
    finished_rows(&mut rows, finished, hidden, hidden > 0);
    rows
}

/// The tasks menu (decision 2): a heading per owning conversation, the main
/// one first and then each subagent in the conversation menu's order, over
/// its tasks in the order the agent published them, each with its state and
/// kind, then its summary or description. A task whose owner isn't held
/// goes under `Main conversation`; the agent's own turn isn't listed; a
/// conversation with no task has no heading. With `finished` hidden, a task
/// that ended is left out, its heading with the last of them, and the last
/// row shows them.
pub fn tasks_menu(children: &[Child], tasks: &[BackgroundTask], finished: Finished) -> Vec<MenuEntry> {
    let owner = |task: &BackgroundTask| match task.thread {
        Some(thread) if children.iter().any(|child| child.thread == thread) => Shown::Child(thread),
        Some(_) | None => Shown::Main,
    };
    let listed: Vec<&BackgroundTask> = tasks.iter().filter(|task| listed(task)).collect();
    let ended = listed.iter().filter(|task| !task.state.is_live()).count();
    let lists = |task: &BackgroundTask| match finished {
        Finished::Shown => true,
        Finished::Hidden => task.state.is_live(),
    };
    let mut owners: Vec<(Shown, &str)> = vec![(Shown::Main, MAIN_CONVERSATION)];
    owners.extend(tree(children).into_iter().map(|(child, _)| (Shown::Child(child.thread), child.name.as_str())));
    let mut rows: Vec<MenuEntry> = Vec::new();
    for (own, name) in owners {
        let held: Vec<&&BackgroundTask> = listed.iter().filter(|task| owner(task) == own && lists(task)).collect();
        if held.is_empty() {
            continue;
        }
        if !rows.is_empty() {
            rows.push(MenuEntry::Separator);
        }
        rows.push(MenuEntry::Label(name.to_string().into()));
        for task in held {
            let mut description = format!("{} · {}", task.state.name(), task.kind.name());
            if let Some(more) = task.summary.as_ref().or(task.description.as_ref()).filter(|more| !more.trim().is_empty()) {
                description.push_str(&format!(" · {more}"));
            }
            let item = MenuItem::new(task.name.clone()).key(BackgroundChoice::Task(task.id.clone()).key()).description(description);
            rows.push(MenuEntry::Item(item));
        }
    }
    finished_rows(&mut rows, finished, ended, ended > 0);
    rows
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

/// The directory's label cut to its last part, `…/last` (decision 3, step
/// 6): `~/src/brindle` is `…/brindle`, `host:~/src/api` is `…/api`, a label
/// of one part is itself, and the root is itself.
pub fn short_dir(label: &str) -> String {
    let trimmed = label.trim_end_matches(['/', '\\']);
    match trimmed.rsplit_once(['/', '\\']) {
        Some((_, last)) if !last.is_empty() => format!("…/{last}"),
        Some(_) | None => label.to_string(),
    }
}

/// The tooltip over the line's conversation item, holding what the width
/// took from it and from the directory before it: the conversation's whole
/// `name` once its label is `cut`, after the directory's full path once the
/// directory is `gone` from the line (its own tooltip went with it). `None`
/// while the line says both itself.
pub fn conversation_tip(name: &str, cut: bool, gone: Option<&str>) -> Option<String> {
    match (gone, cut) {
        (Some(path), true | false) => Some(format!("{path} › {name}")),
        (None, true) => Some(name.to_string()),
        (None, false) => None,
    }
}

/// `text` cut to the longest prefix, in characters, that with an ellipsis
/// after it `fits` (decision 3, steps 8 and 9): the text itself while it
/// fits, and the ellipsis alone when no prefix does. `fits` is asked of
/// the whole candidate, so a width measured by the text system is exact for
/// right-to-left and combined text; the search asks it about
/// `log2(characters)` candidates.
pub fn ellipsize(text: &str, mut fits: impl FnMut(&str) -> bool) -> String {
    if fits(text) {
        return text.to_string();
    }
    let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    let candidate = |count: usize| format!("{}…", &text[..ends.get(count).copied().unwrap_or(text.len())]);
    let (mut low, mut high) = (0, ends.len());
    // The most characters kept whose candidate fits (0 if none).
    while low < high {
        let middle = (low + high).div_ceil(2);
        if fits(&candidate(middle)) {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    candidate(low)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::TaskState;

    /// The short directory keeps the last part after an ellipsis; a label
    /// of one part, the root and a trailing separator are handled.
    #[test]
    fn a_short_directory_is_its_last_part() {
        assert_eq!(short_dir("~/src/brindle"), "…/brindle");
        assert_eq!(short_dir("host:~/src/api/"), "…/api");
        assert_eq!(short_dir("C:\\src\\api"), "…/api");
        assert_eq!(short_dir("~"), "~");
        assert_eq!(short_dir("/"), "/");
        assert_eq!(short_dir("api"), "api");
    }

    /// What the width took is in the tooltip: the whole name of a cut one,
    /// the path of a directory that went, and nothing while both show.
    #[test]
    fn the_conversations_tooltip_holds_what_the_width_took() {
        assert_eq!(conversation_tip("Explore the code", false, None), None);
        assert_eq!(conversation_tip("Explore the code", true, None).as_deref(), Some("Explore the code"));
        assert_eq!(conversation_tip("Explore the code", true, Some("/w/api")).as_deref(), Some("/w/api › Explore the code"));
        assert_eq!(conversation_tip("Plan", false, Some("/w/api")).as_deref(), Some("/w/api › Plan"), "the path has nowhere else");
    }

    /// A label is cut at a character with an ellipsis, as far as it fits,
    /// whatever its script: whole while it fits, the ellipsis alone at the
    /// least.
    #[test]
    fn a_label_is_cut_to_the_longest_prefix_that_fits() {
        let width = |text: &str| text.chars().count();
        let fits = |limit: usize| move |text: &str| width(text) <= limit;
        assert_eq!(ellipsize("Explore", fits(7)), "Explore");
        assert_eq!(ellipsize("Explore the code", fits(8)), "Explore…");
        assert_eq!(ellipsize("Explore the code", fits(1)), "…");
        assert_eq!(ellipsize("Explore the code", fits(0)), "…", "never fewer than the ellipsis");
        assert_eq!(ellipsize("", fits(0)), "");
        assert_eq!(ellipsize("שלום עולם", fits(5)), "שלום…", "right-to-left text is cut in its logical order");
        assert_eq!(ellipsize("日本語のテキスト", fits(4)), "日本語…");
    }

    /// The line's parts in their order (`agents-git-in-breadcrumb`, decision
    /// 1): the directory and the git badges share the first segment, the
    /// conversation and the tasks follow, one each; a first segment with
    /// neither is not there, so no separator comes before the conversation.
    #[test]
    fn the_lines_first_segment_holds_the_directory_and_the_badges() {
        use LinePart::{Conversation, Directory, Git, Tasks};
        assert_eq!(line_segments(true, true, true), [vec![Directory, Git], vec![Conversation], vec![Tasks]]);
        assert_eq!(line_segments(true, true, false), [vec![Directory, Git], vec![Conversation]]);
        assert_eq!(line_segments(true, false, true), [vec![Directory], vec![Conversation], vec![Tasks]]);
        assert_eq!(line_segments(false, true, true), [vec![Git], vec![Conversation], vec![Tasks]], "the badges stay first");
        assert_eq!(line_segments(false, true, false), [vec![Git], vec![Conversation]]);
        assert_eq!(line_segments(false, false, true), [vec![Conversation], vec![Tasks]], "no separator before the conversation");
        assert_eq!(line_segments(false, false, false), [vec![Conversation]]);
    }

    /// The keyboard stops, in the line's order: the badges, the conversation
    /// button while it is a menu, the tasks button; never the directory.
    #[test]
    fn the_lines_stops_follow_its_order() {
        use LinePart::{Conversation, Git, Tasks};
        assert_eq!(line_stops(true, true, true), [Git, Conversation, Tasks]);
        assert_eq!(line_stops(true, false, true), [Git, Tasks], "a conversation with no menu is no stop");
        assert_eq!(line_stops(false, true, true), [Conversation, Tasks]);
        assert_eq!(line_stops(true, true, false), [Git, Conversation]);
        assert_eq!(line_stops(false, false, false), []);
    }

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

    fn owned(id: &str, thread: u32, state: TaskState) -> BackgroundTask {
        BackgroundTask { thread: Some(ThreadId(thread)), ..task(id, TaskKind::Shell, state) }
    }

    /// Each row as a line: a label in brackets, a separator as `--`, an
    /// item's label, description, `*` when checked and its mark, indented
    /// by its depth.
    fn lines(rows: &[MenuEntry]) -> Vec<String> {
        rows.iter()
            .map(|entry| match entry {
                MenuEntry::Label(label) => format!("[{label}]"),
                MenuEntry::Separator => "--".into(),
                MenuEntry::Item(item) => {
                    let mut line = format!("{}{}", "  ".repeat(item.indent), item.label);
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

    fn running(thread: u32, name: &str) -> Child {
        child(thread, None, name, ChildState::Running)
    }

    /// No subagent: the conversation item reads `Main conversation` with no
    /// menu, and the tasks item is absent without a task.
    #[test]
    fn a_session_with_no_subagents_has_a_plain_conversation_and_no_tasks() {
        let line = dock_line(&[], &[], Shown::Main, false, &[]);
        assert_eq!(line.conversation, ConversationItem { label: "Main conversation".into(), menu: false, waiting: false });
        assert_eq!(line.tasks, None);
        assert_eq!(lines(&conversation_menu(&[], Shown::Main, false, &[], Finished::Hidden)), ["Main conversation *"]);
        assert!(tasks_menu(&[], &[], Finished::Hidden).is_empty());
    }

    /// With a subagent the item is a menu, naming the shown conversation.
    #[test]
    fn the_conversation_item_names_what_is_shown() {
        let children = [running(1, "Explore")];
        let main = dock_line(&children, &[], Shown::Main, false, &[]);
        assert_eq!((main.conversation.label.as_str(), main.conversation.menu), ("Main conversation", true));
        let own = dock_line(&children, &[], Shown::Child(ThreadId(1)), false, &[]);
        assert_eq!(own.conversation.label, "Explore");
    }

    /// The tasks item counts those that run or are paused, and reads `Tasks`
    /// once every one has ended; the agent's own turn isn't a task here.
    #[test]
    fn the_tasks_item_counts_what_runs_or_is_paused() {
        let shell = |id: &str, state| task(id, TaskKind::Shell, state);
        let one = dock_line(&[], &[shell("a", TaskState::Running)], Shown::Main, false, &[]);
        let item = one.tasks.unwrap();
        assert_eq!((item.words.as_str(), item.short.as_str(), item.running), ("1 task", "1", 1));
        let two = [shell("a", TaskState::Running), shell("b", TaskState::Paused), shell("c", TaskState::Completed)];
        let item = dock_line(&[], &two, Shown::Main, false, &[]).tasks.unwrap();
        assert_eq!((item.words.as_str(), item.short.as_str()), ("2 tasks", "2"), "a paused one counts, an ended one doesn't");
        let ended = [shell("a", TaskState::Stopped)];
        let item = dock_line(&[], &ended, Shown::Main, false, &[]).tasks.unwrap();
        assert_eq!((item.words.as_str(), item.short.as_str(), item.running), ("Tasks", "Tasks", 0));
        let turn = [task("autonomous-turn-1", TaskKind::Turn, TaskState::Running)];
        assert_eq!(dock_line(&[], &turn, Shown::Main, true, &[]).tasks, None, "the agent's own turn isn't listed");
    }

    /// The spec's nesting: a subagent started by another sits under it,
    /// indented, whatever started in between.
    #[test]
    fn the_conversation_menu_lists_each_subagent_under_its_parent() {
        let children = [
            running(1, "Explore"),
            child(2, None, "Plan", ChildState::Ended { end: ChildEnd::Completed }),
            child(3, Some(1), "code-reviewer", ChildState::Running),
            child(4, Some(3), "linter", ChildState::Running),
        ];
        assert_eq!(
            lines(&conversation_menu(&children, Shown::Main, false, &[], Finished::Shown)),
            [
                "Main conversation *",
                "[Subagents]",
                "Explore !running",
                "  code-reviewer !running",
                "    linter !running",
                "Plan !completed",
                "--",
                "Hide finished",
            ]
        );
        let shown = lines(&conversation_menu(&children, Shown::Child(ThreadId(3)), false, &[], Finished::Shown));
        assert_eq!(shown[0], "Main conversation");
        assert_eq!(shown[3], "  code-reviewer * !running");
    }

    /// Sixty-four subagents, each started by the one before, are 64 rows:
    /// none lost, in order, each one deeper.
    #[test]
    fn a_deep_chain_of_sixty_four_subagents_keeps_every_row() {
        let children: Vec<Child> =
            (1..=64).map(|n| child(n, n.checked_sub(1).filter(|parent| *parent > 0), &format!("s{n}"), ChildState::Running)).collect();
        let rows = conversation_menu(&children, Shown::Main, false, &[], Finished::Shown);
        let items: Vec<&MenuItem> = rows.iter().filter_map(MenuEntry::item).collect();
        assert_eq!(items.len(), 65);
        assert_eq!(items[64].label.as_ref() as &str, "s64");
        assert_eq!(items[64].indent, 63);
    }

    /// A conversation not shown that waits says so, in place of its state:
    /// each row says one thing. The shown one keeps its state, and the main
    /// conversation, which has none, says nothing.
    #[test]
    fn a_waiting_conversation_not_shown_is_marked() {
        let children = [child(1, None, "Explore", ChildState::Blocked), running(2, "Plan")];
        let waiting = waiting_threads(&children, &[]);
        assert_eq!(waiting, [ThreadId(1)]);
        let main = lines(&conversation_menu(&children, Shown::Main, false, &waiting, Finished::Hidden));
        assert_eq!(main, ["Main conversation *", "[Subagents]", "Explore !Waiting for approval", "Plan !running"]);
        let explore = lines(&conversation_menu(&children, Shown::Child(ThreadId(1)), true, &waiting, Finished::Hidden));
        assert_eq!(explore[0], "Main conversation !Waiting for approval");
        assert_eq!(explore[2], "Explore * !waiting", "the shown one keeps its state");
        let shown_main = lines(&conversation_menu(&children, Shown::Main, true, &waiting, Finished::Hidden));
        assert_eq!(shown_main[0], "Main conversation *", "its requests are on screen");
    }

    /// A request in the main conversation names its subagent, whatever its
    /// record's state says.
    #[test]
    fn a_subagent_with_a_request_in_main_waits() {
        use crate::agent::transcript::{Entry, EntryId};
        let children = [running(1, "Explore")];
        let ask = Ask {
            thread: ThreadId(1),
            entry: EntryId(4),
            request: Entry::Permission { call: None, title: "t".into(), options: Vec::new(), outcome: None, description: None, asks: None },
            call: None,
        };
        assert_eq!(waiting_threads(&children, &[ask]), [ThreadId(1)]);
        assert_eq!(waiting_threads(&children, &[]), []);
    }

    /// The `waiting` badge: only while a request waits that the conversation
    /// on screen doesn't show, and never with the main conversation on
    /// screen.
    #[test]
    fn the_waiting_badge_follows_what_is_not_on_screen() {
        let children = [child(1, None, "Explore", ChildState::Blocked), running(2, "Plan")];
        let waiting = waiting_threads(&children, &[]);
        let badge = |shown, main_waits, waiting: &[ThreadId]| dock_line(&children, &[], shown, main_waits, waiting).conversation.waiting;
        assert!(!badge(Shown::Main, true, &waiting), "main is on screen: every request shows there");
        assert!(badge(Shown::Child(ThreadId(2)), false, &waiting), "another subagent waits");
        assert!(badge(Shown::Child(ThreadId(2)), true, &[]), "the main conversation waits");
        assert!(!badge(Shown::Child(ThreadId(1)), false, &waiting), "the shown one's own request shows in it");
        assert!(badge(Shown::Child(ThreadId(1)), true, &waiting), "its own, and main's");
        assert!(!badge(Shown::Child(ThreadId(2)), false, &[]), "answered: gone");
    }

    /// The tasks menu: a heading per owning conversation, main first, then
    /// in the conversation menu's order; a task whose owner isn't held goes
    /// under main; the agent's own turn isn't listed.
    #[test]
    fn the_tasks_menu_groups_tasks_by_owner() {
        let children = [running(1, "Explore"), child(2, None, "Plan", ChildState::Running), child(3, Some(1), "Review", ChildState::Running)];
        let mut ping = task("ping", TaskKind::Shell, TaskState::Running);
        ping.description = Some("ping 127.0.0.1".into());
        let mut tasks = vec![
            owned("watch", 1, TaskState::Running),
            ping,
            owned("review-build", 3, TaskState::Paused),
            owned("orphan", 99, TaskState::Completed),
            task("autonomous-turn-1", TaskKind::Turn, TaskState::Running),
            owned("plan-lint", 2, TaskState::Running),
        ];
        tasks[2].summary = Some("waiting for CI".into());
        assert_eq!(
            lines(&tasks_menu(&children, &tasks, Finished::Shown)),
            [
                "[Main conversation]",
                "ping (running · shell · ping 127.0.0.1)",
                "orphan (completed · shell)",
                "--",
                "[Explore]",
                "watch (running · shell)",
                "--",
                "[Review]",
                "review-build (paused · shell · waiting for CI)",
                "--",
                "[Plan]",
                "plan-lint (running · shell)",
                "--",
                "Hide finished",
            ]
        );
        assert!(tasks_menu(&children, &[], Finished::Hidden).is_empty());
        assert!(tasks_menu(&children, &[], Finished::Shown).is_empty(), "no task, no row");
        let folded = lines(&tasks_menu(&children, &tasks, Finished::Hidden));
        assert!(!folded.iter().any(|line| line.starts_with("orphan")), "{folded:?}");
        assert_eq!(&folded[folded.len() - 2..], ["--", "Show 1 finished"]);
    }

    /// A conversation with no task has no heading, and an ended task is
    /// listed as ended once the list shows them.
    #[test]
    fn an_ended_task_is_listed_and_a_conversation_without_one_has_no_heading() {
        let children = [running(1, "Explore")];
        let tasks = [task("done", TaskKind::Shell, TaskState::Completed)];
        assert_eq!(
            lines(&tasks_menu(&children, &tasks, Finished::Shown)),
            ["[Main conversation]", "done (completed · shell)", "--", "Hide finished"]
        );
    }

    /// The tasks menu hides each task that ended, whatever its end, and a
    /// heading with none left; with nothing live it is the row alone, no
    /// separator over nothing.
    #[test]
    fn the_tasks_menu_hides_ended_tasks_and_their_headings() {
        let children = [running(1, "Explore")];
        let tasks = [
            task("dev", TaskKind::Shell, TaskState::Running),
            task("paused", TaskKind::Monitor, TaskState::Paused),
            owned("build", 1, TaskState::Completed),
            owned("lint", 1, TaskState::Failed),
            task("old", TaskKind::Shell, TaskState::Stopped),
            task("gone", TaskKind::Shell, TaskState::Lost),
        ];
        assert_eq!(
            lines(&tasks_menu(&children, &tasks, Finished::Hidden)),
            [
                "[Main conversation]",
                "dev (running · shell)",
                "paused (paused · monitor)",
                "--",
                "Show 4 finished"
            ],
            "no Explore heading: both its tasks ended"
        );
        let shown = lines(&tasks_menu(&children, &tasks, Finished::Shown));
        assert_eq!(shown.len(), 11, "{shown:?}");
        assert!(shown.contains(&"[Explore]".to_string()));
        assert_eq!(&shown[shown.len() - 2..], ["--", "Hide finished"]);
        let ended = [task("old", TaskKind::Shell, TaskState::Stopped), task("gone", TaskKind::Shell, TaskState::Lost)];
        assert_eq!(lines(&tasks_menu(&children, &ended, Finished::Hidden)), ["Show 2 finished"]);
        let live = [task("dev", TaskKind::Shell, TaskState::Running)];
        let folded = lines(&tasks_menu(&children, &live, Finished::Hidden));
        assert_eq!(folded, ["[Main conversation]", "dev (running · shell)"], "nothing hidden: no row");
    }

    /// Every end hides the same, and what runs, waits, is on screen, or has
    /// a live one under it stays, with `Subagents` only over a row.
    #[test]
    fn the_conversation_menu_hides_ended_subagents_but_what_the_rest_needs() {
        use crate::agent::transcript::ChildEnd::{Cancelled, Completed, Disconnected, Failed, Other};
        let ended = |end| ChildState::Ended { end };
        let children = [
            running(1, "Explore"),
            child(2, None, "List files", ended(Completed)),
            child(3, None, "Check links", ended(Failed)),
            child(4, None, "Cancelled one", ended(Cancelled)),
            child(5, None, "Dropped", ended(Disconnected)),
            child(6, None, "Odd", ended(Other { name: "timeout".into() })),
            child(7, None, "Runner", ChildState::Blocked),
        ];
        let waiting = waiting_threads(&children, &[]);
        let folded = lines(&conversation_menu(&children, Shown::Main, false, &waiting, Finished::Hidden));
        assert_eq!(
            folded,
            [
                "Main conversation *",
                "[Subagents]",
                "Explore !running",
                "Runner !Waiting for approval",
                "--",
                "Show 5 finished"
            ]
        );
        let all = lines(&conversation_menu(&children, Shown::Main, false, &waiting, Finished::Shown));
        assert_eq!(all.len(), 11);
        assert_eq!(all[3], "List files !completed", "in place, in start order");
        assert_eq!(&all[all.len() - 2..], ["--", "Hide finished"]);
        // The ended one on screen stays, and is the one row of its kind.
        let shown = lines(&conversation_menu(&children, Shown::Child(ThreadId(3)), false, &waiting, Finished::Hidden));
        assert!(shown.contains(&"Check links * !failed".to_string()), "{shown:?}");
        assert_eq!(shown.last().map(String::as_str), Some("Show 4 finished"));
    }

    /// An ended parent with a live one anywhere under it stays, as does one
    /// above the conversation on screen, so no row is indented under
    /// nothing.
    #[test]
    fn an_ended_parent_stays_over_a_live_or_shown_descendant() {
        let done = ChildState::Ended { end: ChildEnd::Completed };
        let children = [
            child(1, None, "Plan", done.clone()),
            child(2, Some(1), "Review", done.clone()),
            child(3, Some(2), "linter", ChildState::Running),
            child(4, None, "Old", done.clone()),
            child(5, Some(4), "Older", done.clone()),
        ];
        assert_eq!(
            lines(&conversation_menu(&children, Shown::Main, false, &[], Finished::Hidden)),
            [
                "Main conversation *",
                "[Subagents]",
                "Plan !completed",
                "  Review !completed",
                "    linter !running",
                "--",
                "Show 2 finished"
            ]
        );
        let shown = lines(&conversation_menu(&children, Shown::Child(ThreadId(5)), false, &[], Finished::Hidden));
        assert_eq!(
            &shown[2..],
            ["Plan !completed", "  Review !completed", "    linter !running", "Old !completed", "  Older * !completed"],
            "an ended shown row keeps its parent; nothing is left to show"
        );
    }

    /// With nothing live the menu holds the main conversation and the row,
    /// with no `Subagents` over nothing; with nothing ended, no row; and
    /// expanded with nothing to fold, no row either.
    #[test]
    fn the_conversation_menu_with_nothing_live_has_no_heading() {
        let done = |thread| child(thread, None, "x", ChildState::Ended { end: ChildEnd::Completed });
        let children = [done(1), done(2), done(3)];
        assert_eq!(
            lines(&conversation_menu(&children, Shown::Main, false, &[], Finished::Hidden)),
            ["Main conversation *", "--", "Show 3 finished"]
        );
        assert_eq!(lines(&conversation_menu(&[running(1, "Explore")], Shown::Main, false, &[], Finished::Hidden)).len(), 3);
        assert_eq!(
            lines(&conversation_menu(&[running(1, "Explore")], Shown::Main, false, &[], Finished::Shown)),
            ["Main conversation *", "[Subagents]", "Explore !running"],
            "nothing ended: nothing to show or hide"
        );
    }

    /// The row keeps the menu open and names what choosing it sets.
    #[test]
    fn the_finished_row_keeps_the_menu_open() {
        let children = [child(1, None, "x", ChildState::Ended { end: ChildEnd::Failed })];
        let toggle = |finished| {
            let rows = conversation_menu(&children, Shown::Main, false, &[], finished);
            rows.last().and_then(MenuEntry::item).cloned().expect("a last item")
        };
        let show = toggle(Finished::Hidden);
        assert!(show.keeps_open);
        assert_eq!(BackgroundChoice::of_key(&show.key), Some(BackgroundChoice::Finished(Finished::Shown)));
        let hide = toggle(Finished::Shown);
        assert!(hide.keeps_open);
        assert_eq!(hide.label.as_ref() as &str, "Hide finished");
        assert_eq!(BackgroundChoice::of_key(&hide.key), Some(BackgroundChoice::Finished(Finished::Hidden)));
        let rows = conversation_menu(&children, Shown::Main, false, &[], Finished::Hidden);
        assert!(rows.iter().filter_map(MenuEntry::item).filter(|item| item.keeps_open).count() == 1, "only the row");
        assert_eq!(finished_key(&rows), Some(show.key.clone()));
        assert_eq!(finished_key(&conversation_menu(&[], Shown::Main, false, &[], Finished::Hidden)), None);
    }

    /// Each choice's key names it again.
    #[test]
    fn a_choices_key_names_it_again() {
        let choices = [
            BackgroundChoice::Conversation(Shown::Main),
            BackgroundChoice::Conversation(Shown::Child(ThreadId(7))),
            BackgroundChoice::Task("task:with:colons".into()),
            BackgroundChoice::Finished(Finished::Shown),
            BackgroundChoice::Finished(Finished::Hidden),
        ];
        for choice in choices {
            assert_eq!(BackgroundChoice::of_key(&choice.key()), Some(choice.clone()), "{choice:?}");
        }
        assert_eq!(BackgroundChoice::of_key(&ItemKey::new("thread:x")), None);
        assert_eq!(BackgroundChoice::of_key(&ItemKey::new("other")), None);
    }
}
