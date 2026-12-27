//! Subagent conversations in an agent zone (OpenSpec change
//! `agents-air-background-work`, decision 13): which conversation the zone
//! shows, the dock line's items and menus over it (`agents-breadcrumb-menus`),
//! Next and Previous Subagent, the way back to the main conversation
//! when a shown subagent's record goes. The [`Threads`] part holds
//! the session's subagents, background tasks, goal and the subagents'
//! pending requests as the main
//! transcript last had them, the shown conversation, and the shown
//! subagent's copy with its paging; the view reads the shown subagent's
//! list through [`Which`].
//!
//! A whole pure module (`fcis R1`–`R3`): plain values in and out.

use gpui::SharedString;

use crate::agent::markdown::PartPlace;
use crate::agent::shared::Changes;
use crate::agent::tool::{self, BackgroundLine, MessageLine, SubagentLine};
use crate::agent::transcript::{
    Ask, BackgroundTask, Child, ChildState, Entry, EntryId, Goal, GoalAction, PAGE_BYTES, ThreadId, ToolStatus, Transcript,
    Window,
};

use super::asks::{AskRow, ask_rows, asker};
use super::attention::WorkingRow;
use super::background::Finished;
use super::list::change::{Copied, Due};
use super::list::{ChatList, Context};
use super::paging::{Earlier, Fetch, Pages};
use super::{Block, ChatModel, Splice, TailItem, ZoneSheet};

/// The conversation an agent zone shows: each window's own choice, never
/// on the wire.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    Main,
    Child(ThreadId),
}

impl Shown {
    /// The subagent shown, or `None` for the main conversation: what an
    /// `AGENT_WATCH` names.
    pub fn thread(self) -> Option<ThreadId> {
        match self {
            Self::Main => None,
            Self::Child(thread) => Some(thread),
        }
    }
}

/// Subagent `thread`'s record, if the session holds one.
fn record(children: &[Child], thread: ThreadId) -> Option<&Child> {
    children.iter().find(|child| child.thread == thread)
}

/// Whether subagent `child`'s conversation holds a pending permission
/// request: the server says so as its `Blocked` state.
pub fn waits(child: &Child) -> bool {
    match child.state {
        ChildState::Blocked => true,
        ChildState::Running | ChildState::Ended { .. } => false,
    }
}

/// How many entries a trim marker says were trimmed (decision 7): the
/// log's drops, when the copy's window has no entry before it that can be
/// fetched (a window with earlier entries shows the Earlier row instead),
/// and some were dropped.
pub fn trim_marker(window: Option<Window>, dropped: u64) -> Option<u64> {
    (window.is_none() && dropped > 0).then_some(dropped)
}

/// The trim marker's words: `142 earlier entries trimmed`, `1 earlier entry
/// trimmed`.
pub fn trim_marker_words(count: u64) -> String {
    format!("{count} earlier {} trimmed", if count == 1 { "entry" } else { "entries" })
}

/// The subagents in the order a menu lists them (OpenSpec change
/// `agents-breadcrumb-menus`, decision 2): each below the subagent that
/// started it, the ones the main conversation started and the children of
/// each in the order they started, with how deep each sits. A subagent whose
/// parent the session doesn't hold is listed as one of main's. Every record
/// appears once, a loop (which a correct server never sends) included.
pub fn tree(children: &[Child]) -> Vec<(&Child, usize)> {
    let held = |thread: Option<ThreadId>| thread.is_some_and(|thread| children.iter().any(|child| child.thread == thread));
    let mut out: Vec<(&Child, usize)> = Vec::with_capacity(children.len());
    let mut seen = vec![false; children.len()];
    // Depth first with a stack, so a chain of 64 can't run the stack out.
    for (at, root) in children.iter().enumerate() {
        if held(root.parent) {
            continue;
        }
        let mut stack = vec![(at, 0_usize)];
        while let Some((index, depth)) = stack.pop() {
            if std::mem::replace(&mut seen[index], true) {
                continue;
            }
            let child = &children[index];
            out.push((child, depth));
            for (next, own) in children.iter().enumerate().rev() {
                if own.parent == Some(child.thread) && own.thread != child.thread && !seen[next] {
                    stack.push((next, depth + 1));
                }
            }
        }
    }
    // A loop has no root: its members come last, in the order held.
    for (at, child) in children.iter().enumerate() {
        if !seen[at] {
            out.push((child, 0));
            seen[at] = true;
        }
    }
    out
}

/// Which way Next and Previous Subagent step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Previous,
    Next,
}

/// The conversation Next or Previous Subagent shows, among the subagents in
/// the order they started: from the main conversation Next the first and
/// Previous the newest, from a subagent the one after or before it, staying
/// put at either end; the main conversation stays put with none.
pub fn step(children: &[Child], shown: Shown, step: Step) -> Shown {
    let threads: Vec<ThreadId> = children.iter().map(|child| child.thread).collect();
    let at = match shown {
        Shown::Child(thread) => threads.iter().position(|own| *own == thread),
        Shown::Main => None,
    };
    let target = match (at, step) {
        (None, Step::Next) => threads.first(),
        (None, Step::Previous) => threads.last(),
        (Some(at), Step::Next) => threads.get(at + 1).or(threads.get(at)),
        (Some(at), Step::Previous) => at.checked_sub(1).and_then(|before| threads.get(before)).or(threads.get(at)),
    };
    target.map_or(shown, |thread| Shown::Child(*thread))
}

/// Whether `target` can show, among the session's `children` (decision
/// 13): the main conversation always, a subagent's while its record is
/// held, since every held one has a log (OpenSpec change
/// `agents-breadcrumb-menus`, decision 5).
pub fn can_show(children: &[Child], target: Shown) -> bool {
    match target {
        Shown::Main => true,
        Shown::Child(thread) => record(children, thread).is_some(),
    }
}

/// Whether the zone goes back to the main conversation now: when the shown
/// subagent's record went (a clear).
pub fn shown_went(children: &[Child], shown: Shown) -> bool {
    !can_show(children, shown)
}

/// What the main transcript says of the session's work beside its main
/// conversation, as an absorb copies it.
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundCopy {
    pub children: Vec<Child>,
    pub tasks: Vec<BackgroundTask>,
    pub goal: Option<Goal>,
    /// The subagents' pending requests, oldest first: at most the core's 16
    /// (`MAX_WAITING`), each within one event's size. `None` when none came,
    /// changed or was settled, so a task's or a subagent's change copies
    /// none.
    pub asks: Option<Vec<Ask>>,
}

impl BackgroundCopy {
    /// The copy of `transcript`'s, with its requests when `asks` says they
    /// may have moved.
    pub fn of(transcript: &Transcript, asks: bool) -> Self {
        Self {
            children: transcript.children().to_vec(),
            tasks: transcript.tasks().to_vec(),
            goal: transcript.goal().cloned(),
            asks: asks.then(|| transcript.asks().to_vec()),
        }
    }
}

/// What the zone copies of the watched subagent's fold under the lock.
#[derive(Debug, Clone, PartialEq)]
pub struct ThreadCopy {
    thread: ThreadId,
    changes: Changes,
    entries: Vec<(EntryId, Copied)>,
    /// Where the watched copy starts, for its Earlier row.
    window: Option<Window>,
    /// How many entries the subagent's log lost to a trim in all, for the
    /// trim marker (`agents-breadcrumb-menus`, decision 7).
    dropped: u64,
}

/// Which of the zone's lists a view call reads: the main conversation's,
/// or the shown subagent's (blank until its watch's page comes). The view
/// draws each in a scroller of its own, so the main conversation keeps its
/// scroll position while a subagent shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Main,
    Subagent,
}

/// How a tool call's line is drawn: its own, a subagent's (decision 6) or
/// a backgrounded command's (decision 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolLine {
    Own,
    Subagent(SubagentLine),
    Background(BackgroundLine),
    /// A SendMessage call a message entry names (OpenSpec change
    /// `agents-subagent-spawn-line`, decision 6a): drawn as that entry's
    /// Messaged line, inert, with the resume's own name and task, showing
    /// none of the call's status, result or details.
    Messaged { thread: ThreadId, name: SharedString, task: Option<SharedString> },
}

/// What a press on a tool call's line opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinePress {
    /// Nothing: the line has nothing to open.
    Nothing,
    /// The call's own sheet.
    CallSheet,
    /// The subagent's conversation (decision 6).
    Conversation(ThreadId),
    /// The task's own sheet (`ZoneSheet::Task`), so its Stop is reachable
    /// before the call has anything to show (decision 7, the user's
    /// 2026-12-14 decision).
    TaskSheet(String),
}

impl ToolLine {
    /// What a press on this line opens, with `row` the call's own
    /// [`tool::RowState`]: a subagent's line, its conversation; else the
    /// call's sheet when it has something to show; else a backgrounded
    /// line whose task is known, the task's sheet; else nothing.
    pub fn press(&self, row: tool::RowState) -> LinePress {
        match self {
            Self::Subagent(line) => LinePress::Conversation(line.thread),
            Self::Messaged { thread, .. } => LinePress::Conversation(*thread),
            Self::Own | Self::Background(_) if row.opens() => LinePress::CallSheet,
            Self::Background(BackgroundLine { task: Some(task), .. }) => LinePress::TaskSheet(task.clone()),
            Self::Own | Self::Background(BackgroundLine { task: None, .. }) => LinePress::Nothing,
        }
    }
}

/// The chat model's part for the session's work beside its main
/// conversation (OpenSpec change `agents-model-state-ownership`'s parts):
/// the subagents, tasks and goal, the shown conversation, and the shown
/// subagent's list once its watch's page came. Only its own methods write
/// them.
#[derive(Debug, Clone, Default)]
pub(super) struct Threads {
    children: Vec<Child>,
    tasks: Vec<BackgroundTask>,
    goal: Option<Goal>,
    /// The subagents' pending requests the main conversation shows
    /// (`agents-breadcrumb-menus`, decision 4), oldest first.
    asks: Vec<Ask>,
    /// Each ask as the main conversation draws it, built when the asks are
    /// absorbed.
    rows: Vec<AskRow>,
    shown: Shown,
    /// The shown subagent's conversation, as a list of its own: its
    /// number, so a page of another one never lands in it.
    copy: Option<(ThreadId, ChatList)>,
    /// The shown subagent's Earlier row, as its copy's window says.
    pages: Pages,
    /// How many entries the shown subagent's log lost to trims in all.
    dropped: u64,
    /// What the view reads while the shown subagent's page hasn't come.
    blank: ChatList,
    /// How many times the copy was dropped ([`ChatModel::subagent_epoch`]).
    epoch: u64,
}

impl Threads {
    pub(super) fn children(&self) -> &[Child] {
        &self.children
    }

    pub(super) fn tasks(&self) -> &[BackgroundTask] {
        &self.tasks
    }

    pub(super) fn goal(&self) -> Option<&Goal> {
        self.goal.as_ref()
    }

    pub(super) fn asks(&self) -> &[Ask] {
        &self.asks
    }

    pub(super) fn ask_rows(&self) -> &[AskRow] {
        &self.rows
    }

    /// Task `id`, while the session holds it.
    pub(super) fn task(&self, id: &str) -> Option<&BackgroundTask> {
        self.tasks.iter().find(|task| task.id == id)
    }

    pub(super) fn shown(&self) -> Shown {
        self.shown
    }

    /// The shown subagent's list, once its watch's page came.
    pub(super) fn shown_list(&self) -> Option<&ChatList> {
        match (self.shown, &self.copy) {
            (Shown::Child(shown), Some((thread, list))) if *thread == shown => Some(list),
            (Shown::Child(_) | Shown::Main, _) => None,
        }
    }

    /// The main transcript's subagents, tasks and goal, copied: the zone
    /// goes back to the main conversation when [`shown_went`] says so, and
    /// this says it did.
    fn set(&mut self, copy: BackgroundCopy) -> bool {
        let BackgroundCopy { children, tasks, goal, asks } = copy;
        self.children = children;
        self.tasks = tasks;
        self.goal = goal;
        // The rows follow the requests and their subagents' names alone: up
        // to 16 wait, each with a call's whole detail to render.
        let renamed = self.rows.iter().any(|row| asker(&self.children, row.thread) != row.name);
        if asks.is_some() || renamed {
            let asks = asks.unwrap_or_else(|| self.asks.clone());
            self.rows = ask_rows(&self.children, &asks, (&self.asks, std::mem::take(&mut self.rows)));
            self.asks = asks;
        }
        let back = shown_went(&self.children, self.shown);
        if back {
            self.go_main();
        }
        back
    }

    fn go_main(&mut self) {
        self.shown = Shown::Main;
        self.drop_copy();
    }

    /// The main conversation started over (a replay, a new session): the
    /// core ended the watch, so the shown subagent's copy goes until it is
    /// watched again.
    fn main_reset(&mut self) {
        self.drop_copy();
    }

    fn drop_copy(&mut self) {
        self.epoch += 1;
        self.copy = None;
        self.pages = Pages::default();
        self.dropped = 0;
    }

    /// The shown subagent's list, or a blank one until its page comes.
    fn list(&self) -> &ChatList {
        self.shown_list().unwrap_or(&self.blank)
    }
}

/// What showing a conversation asks the entity to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowStep {
    /// Send `AGENT_WATCH` for this subagent, or its end with `None`, and
    /// drop the watched copy with `None`.
    Watch(Option<ThreadId>),
    /// Nothing to send: the zone stays as it is (and may say why).
    Stay,
}

impl ChatModel {
    /// The conversation the zone shows.
    pub fn shown(&self) -> Shown {
        self.threads.shown()
    }

    /// The session's subagents, in the order they started.
    pub fn subagents(&self) -> &[Child] {
        self.threads.children()
    }

    /// The session's background tasks, in the order the agent published
    /// them.
    pub fn background_tasks(&self) -> &[BackgroundTask] {
        self.threads.tasks()
    }

    /// The agent's goal, while it has one.
    pub fn goal(&self) -> Option<&Goal> {
        self.threads.goal()
    }

    /// Whether the main conversation holds a pending permission request.
    pub fn main_waits(&self) -> bool {
        !self.list.facts().pending.is_empty()
    }

    /// What the dock's line holds after the directory (OpenSpec change
    /// `agents-breadcrumb-menus`, decision 1).
    pub fn dock_line(&self) -> super::background::DockLine {
        let waiting = self.waiting_threads();
        super::background::dock_line(self.threads.children(), self.threads.tasks(), self.threads.shown(), self.main_waits(), &waiting)
    }

    /// The subagents whose conversation holds a pending request.
    fn waiting_threads(&self) -> Vec<ThreadId> {
        super::background::waiting_threads(self.threads.children(), self.threads.asks())
    }

    /// The conversation menu's entries, with the finished rows hidden as a
    /// menu opens or shown as its last row sets (`agents-menus-hide-finished`).
    pub fn conversation_menu(&self, finished: Finished) -> Vec<brindle_ui::MenuEntry> {
        let waiting = self.waiting_threads();
        super::background::conversation_menu(self.threads.children(), self.threads.shown(), self.main_waits(), &waiting, finished)
    }

    /// The tasks menu's entries.
    pub fn tasks_menu(&self, finished: Finished) -> Vec<brindle_ui::MenuEntry> {
        super::background::tasks_menu(self.threads.children(), self.threads.tasks(), finished)
    }

    /// The subagents' pending requests the main conversation shows, oldest
    /// first (decision 4).
    pub fn asks(&self) -> &[Ask] {
        self.threads.asks()
    }

    /// Shows `target` when it can show ([`can_show`]): the watch to send,
    /// or nothing.
    pub fn show(&mut self, target: Shown) -> ShowStep {
        if target == self.threads.shown || !can_show(self.threads.children(), target) {
            return ShowStep::Stay;
        }
        self.threads.shown = target;
        self.threads.drop_copy();
        // A selection is the conversation's it was made in
        // (`agents-chat-selection`, decision 8): the subagent's went with
        // its copy, the main one's goes as it is left.
        self.list.clear_selection();
        // The sheet was the other conversation's.
        self.close_sheet();
        ShowStep::Watch(target.thread())
    }

    /// Next or Previous Subagent ([`step`]), shown as [`ChatModel::show`]
    /// shows it.
    pub fn step_subagent(&mut self, direction: Step) -> ShowStep {
        let target = step(self.threads.children(), self.threads.shown(), direction);
        self.show(target)
    }

    /// The subagent to watch again after a replay ended (decision 14: the
    /// core ends a watch at every replay), if one shows.
    pub fn rewatch(&self) -> Option<ThreadId> {
        self.threads.shown().thread()
    }

    /// A watch the server refused, or one that couldn't go: the zone goes
    /// back to the main conversation when it still shows that subagent,
    /// with why on the notice line. `true` when it went back.
    pub(super) fn watch_refused(&mut self, thread: ThreadId, why: String) -> bool {
        if self.threads.shown() != Shown::Child(thread) {
            return false;
        }
        self.threads.go_main();
        self.close_sheet();
        self.refusal = Some(why);
        true
    }

    /// The shown conversation's entries: the main list's, or the shown
    /// subagent's once its watch's page came (`None` until then).
    pub(super) fn shown_entries(&self) -> Option<&[(EntryId, Entry)]> {
        match self.threads.shown() {
            Shown::Main => Some(self.list.entries()),
            Shown::Child(_) => self.threads.shown_list().map(ChatList::entries),
        }
    }

    /// Each entry of the shown conversation, as its `Debug` reads, for the
    /// entity's tests.
    #[cfg(test)]
    pub fn shown_entry_lines(&self) -> Vec<String> {
        self.shown_entries().unwrap_or_default().iter().map(|(_, entry)| format!("{entry:?}")).collect()
    }

    /// Entry `id` of the shown conversation.
    pub(super) fn shown_held(&self, id: EntryId) -> Option<&Entry> {
        match self.threads.shown() {
            Shown::Main => self.held(id),
            Shown::Child(_) => self.threads.shown_list()?.held(id),
        }
    }

    /// Opens background task `id` (decision 10): a task with a call shows
    /// the conversation it was published on and opens that call's tool
    /// sheet there (once the watch's page comes, when it is a subagent's);
    /// one without opens its own sheet. The watch to send, if the shown
    /// conversation changed; `None` for a task the session doesn't hold, or
    /// a subagent's whose log can't show (the notice line says why).
    pub fn open_task(&mut self, id: &str) -> Option<ShowStep> {
        let task = self.threads.task(id)?;
        // The owner shows, as the spec has it ("Choosing a task shows the
        // conversation that owns it"): the subagent's while its record is
        // held, else main. A call names an entry of its owner's own log, so
        // a task whose owner isn't held opens its own sheet.
        let (target, call) = match task.thread {
            Some(thread) if can_show(self.threads.children(), Shown::Child(thread)) => (Shown::Child(thread), task.call),
            Some(_) => (Shown::Main, None),
            None => (Shown::Main, task.call),
        };
        let step = self.show(target);
        if self.threads.shown() != target {
            return None;
        }
        self.list.close_rows();
        self.set_sheet(match call {
            Some(entry) => ZoneSheet::Tool { entry },
            None => ZoneSheet::Task { id: id.to_string() },
        });
        Some(step)
    }

    /// The main transcript's subagents, tasks and goal, copied (under the
    /// lock: [`ChatModel::copy_changes`]) when `changes` says they may have
    /// moved.
    pub(super) fn copy_background(transcript: &Transcript, changes: &Changes) -> Option<BackgroundCopy> {
        (changes.reset || changes.background_changed || changes.asks_changed)
            .then(|| BackgroundCopy::of(transcript, changes.reset || changes.asks_changed))
    }

    /// Applies a copy of the background, outside the lock: `true` when the
    /// zone went back to the main conversation, so the entity ends the
    /// watch; the notice line says why a gone log can't show.
    pub(super) fn absorb_background(&mut self, copy: BackgroundCopy, reset: bool) -> bool {
        if reset {
            self.threads.main_reset();
        }
        let back = self.threads.set(copy);
        if back {
            self.close_sheet();
        }
        // A subagent's request that came with this copy covers the view.
        self.image_follows();
        back
    }

    /// The first half for the watched subagent's fold, under its lock:
    /// copies of what changed, sized by the zone's copy of that subagent
    /// (all of it when the zone holds none, or another's).
    pub fn copy_thread_changes(&self, thread: ThreadId, transcript: &Transcript, changes: Changes) -> Option<ThreadCopy> {
        if self.threads.shown() != Shown::Child(thread) {
            return None;
        }
        let changes = match &self.threads.copy {
            Some((held, _)) if *held == thread => changes,
            Some(_) | None => Changes { reset: true, ..changes },
        };
        let empty = ChatList::default();
        let list = match &self.threads.copy {
            Some((held, list)) if *held == thread => list,
            Some(_) | None => &empty,
        };
        let entries = list.copy_entries(transcript, &changes);
        Some(ThreadCopy { thread, changes, entries, window: transcript.window(), dropped: transcript.dropped() })
    }

    /// The second half, outside the lock: the shown subagent's list takes
    /// the copy, and its Earlier row follows the copy's window. Drawn by
    /// the next [`ChatModel::draw_subagent`].
    pub fn absorb_thread(&mut self, copy: ThreadCopy) {
        let ThreadCopy { thread, changes, entries, window, dropped } = copy;
        if self.threads.shown() != Shown::Child(thread) {
            return;
        }
        let fresh = !matches!(&self.threads.copy, Some((held, _)) if *held == thread);
        if fresh {
            self.threads.copy = Some((thread, ChatList::of(&self.profile)));
        }
        if let Some((_, list)) = &mut self.threads.copy {
            list.absorb(&changes, entries);
        }
        self.threads.pages.follow(window, changes.reset, changes.prepended.is_some());
        self.threads.dropped = dropped;
        // The sheet closes with its entry gone.
        self.sheet_follows();
        self.image_follows();
    }

    /// The list `which` names.
    pub(super) fn list_of(&self, which: Which) -> &ChatList {
        match which {
            Which::Main => &self.list,
            Which::Subagent => self.threads.list(),
        }
    }

    /// The list `which` names, to change: `None` for a subagent's until its
    /// watch's page came.
    pub(super) fn list_of_mut(&mut self, which: Which) -> Option<&mut ChatList> {
        match which {
            Which::Main => Some(&mut self.list),
            Which::Subagent => match (self.threads.shown, &mut self.threads.copy) {
                (Shown::Child(shown), Some((held, list))) if *held == shown => Some(list),
                (Shown::Child(_) | Shown::Main, _) => None,
            },
        }
    }

    /// The list of the conversation shown: the main one's, or the shown
    /// subagent's (the sheet's and the pending permissions' list).
    pub(super) fn shown_list(&self) -> &ChatList {
        self.list_of(self.shown_which())
    }

    /// Whether the shown conversation has a step group whose summary spins,
    /// as a running subagent keeps one after the turn ended: the view wants
    /// the motion clock while it does.
    pub fn steps_moving(&self) -> bool {
        self.shown_list().steps_moving()
    }

    /// Which list the zone shows.
    pub fn shown_which(&self) -> Which {
        match self.threads.shown() {
            Shown::Main => Which::Main,
            Shown::Child(_) => Which::Subagent,
        }
    }

    /// What the shown subagent's list reads of the zone: the main list's
    /// context, as the list of the subagent's conversation, with no start.
    fn subagent_context(&self) -> Context<'_> {
        Context { start: None, thread: self.threads.shown().thread(), asked: &[], ..self.list_context() }
    }

    /// The shown subagent's list, to change, with what it reads; `None`
    /// until its watch's page came.
    fn subagent_in_context(&mut self) -> Option<(&mut ChatList, Context<'_>)> {
        let thread = self.threads.shown().thread();
        let Threads { children, tasks, copy, shown, .. } = &mut self.threads;
        let list = match (*shown, copy) {
            (Shown::Child(shown), Some((held, list))) if *held == shown => list,
            (Shown::Child(_) | Shown::Main, _) => return None,
        };
        let context = Context {
            session: &self.session,
            profile: &self.profile,
            start: None,
            transcript: self.transcript,
            details: self.details,
            children,
            tasks,
            thread,
            asked: &[],
        };
        Some((list, context))
    }

    /// The blocks of list `which`.
    pub fn blocks_of(&self, which: Which) -> &[Block] {
        self.list_of(which).blocks()
    }

    /// Diff item `item` of tool entry `entry` in list `which`, whole: what
    /// the highlighter tokenizes, whatever part of it a block draws.
    pub fn tool_change_of(&self, which: Which, entry: EntryId, item: usize) -> Option<&crate::agent::transcript::FileChange> {
        self.list_of(which).tool_change(entry, item)
    }

    /// Diff item `item` of the call subagent `thread`'s request `entry` is
    /// about, whole, as [`ChatModel::tool_change_of`] gives a list's.
    pub fn ask_change(&self, thread: ThreadId, entry: EntryId, item: usize) -> Option<&crate::agent::transcript::FileChange> {
        let ask = self.threads.asks().iter().find(|ask| (ask.thread, ask.entry) == (thread, entry))?;
        tool::change(ask.call.as_ref()?, item)
    }

    /// Which session's log the main conversation's entries are of
    /// ([`ChatList::log`]).
    pub fn log(&self) -> u64 {
        self.list.log()
    }

    /// The items of list `which`: its blocks, then its working row.
    pub fn item_count_of(&self, which: Which) -> usize {
        match which {
            Which::Main => self.item_count(),
            Which::Subagent => self.threads.list().item_count(&self.subagent_context()),
        }
    }

    /// The items after list `which`'s blocks as they should be now.
    pub fn tail_of(&self, which: Which) -> Vec<TailItem> {
        match which {
            Which::Main => self.tail_now(),
            Which::Subagent => self.threads.list().tail_now(&self.subagent_context()),
        }
    }

    /// List `which`'s working row: the main one's, or `Working…` while the
    /// shown subagent runs and nothing in it waits on the person.
    pub fn working_row_of(&self, which: Which) -> Option<WorkingRow> {
        match which {
            Which::Main => self.working_row(),
            Which::Subagent => self.subagent_context().working(self.threads.list().facts().asks()),
        }
    }

    /// Entry `id` of list `which`'s parts' places in the dump's numbering.
    pub fn part_places_of(&self, which: Which, id: EntryId) -> Vec<PartPlace> {
        self.list_of(which).part_places(id)
    }

    /// Entry `id` of list `which`'s whole text, for its copy button.
    pub fn message_text_of(&self, which: Which, id: EntryId) -> Option<&str> {
        self.list_of(which).message_text(id)
    }

    /// Entry `id` of list `which`'s text for its copy button, a placed
    /// attachment as its label in its place.
    pub fn message_copy_of(&self, which: Which, id: EntryId) -> Option<String> {
        self.list_of(which).message_copy(id)
    }

    /// How tool entry `id` of list `which` is drawn, with its `status`,
    /// `exit_failed` and whether the conversation `works`: a subagent's
    /// line when it started one ([`tool::subagent_line`]), else a
    /// backgrounded command's when the agent marked it or a task names it
    /// ([`tool::background_line`]), else its own.
    pub fn tool_line(&self, which: Which, id: EntryId, (status, exit_failed, works): (ToolStatus, bool, bool)) -> ToolLine {
        let log = match which {
            Which::Main => None,
            Which::Subagent => self.threads.shown().thread(),
        };
        let facts = (status, exit_failed, works);
        if let Some(line) = tool::subagent_line(log, id, facts, self.threads.children(), self.session.reports()) {
            return ToolLine::Subagent(line);
        }
        if let Some(MessageLine { thread, name, task }) = self.list_of(which).call_message(id, self.threads.children()) {
            return ToolLine::Messaged { thread, name, task };
        }
        let backgrounded = matches!(self.list_of(which).held(id), Some(Entry::Tool { backgrounded: true, .. }));
        match tool::background_line(log, (id, backgrounded), facts, self.threads.tasks()) {
            Some(line) => ToolLine::Background(line),
            None => ToolLine::Own,
        }
    }

    /// Calls `act` on the list shown with what it reads: nothing while a
    /// subagent shows whose page hasn't come.
    pub(super) fn in_shown(&mut self, act: impl FnOnce(&mut ChatList, &Context) -> Vec<Splice>) -> Vec<Splice> {
        match self.shown_which() {
            Which::Main => {
                let (list, context) = self.list_in_context();
                act(list, &context)
            }
            Which::Subagent => match self.subagent_in_context() {
                Some((list, context)) => act(list, &context),
                None => Vec::new(),
            },
        }
    }

    /// How many times the shown subagent's list started over (another
    /// shown, main shown, a replay): the view's scroller for it starts
    /// over with each, empty, and takes the splices of that list alone.
    pub fn subagent_epoch(&self) -> u64 {
        self.threads.epoch
    }

    /// Draws what the shown subagent's changes marked; nothing while no
    /// subagent's page is held.
    pub fn draw_subagent(&mut self, due: Due) -> Vec<Splice> {
        match self.subagent_in_context() {
            Some((list, context)) => list.draw(due, &context),
            None => Vec::new(),
        }
    }

    /// Whether a settled draw left the shown subagent's growing entries.
    pub fn subagent_draw_left(&self) -> bool {
        self.threads.shown_list().is_some_and(ChatList::draw_left)
    }

    /// The background moved (a subagent's or task's state): the shown
    /// subagent's running rows and working row are checked at its next
    /// draw, as the main list's are.
    pub(super) fn subagent_background_moved(&mut self) {
        if let Some((_, list)) = &mut self.threads.copy {
            list.background_moved();
        }
    }

    /// The shown subagent's Earlier row.
    pub fn subagent_earlier(&self) -> Earlier {
        let thread = self.threads.shown().thread();
        let fetching = thread.is_some_and(|thread| self.ledger.holds(|sent| *sent == super::ledger::Sent::ThreadFetch(thread)));
        self.threads.pages.earlier(fetching)
    }

    /// The trim marker's count (`agents-breadcrumb-menus`, decision 7): how
    /// many entries the shown subagent's log lost to trims, once no earlier
    /// entry can be fetched (the first held entry's number less one); while
    /// some can, the Earlier row says so and no marker shows.
    pub fn subagent_trimmed(&self) -> Option<u64> {
        trim_marker(self.threads.pages.window(), self.threads.dropped)
    }

    /// The fetch of the shown subagent's older entries the row in view
    /// asks for, as [`ChatModel::fetch_due`] decides it for main's: its
    /// thread and where it starts.
    pub fn subagent_fetch_due(&self, row_in_view: bool, was_in_view: bool) -> Option<(ThreadId, Fetch)> {
        let ask = match &self.subagent_earlier() {
            Earlier::Available { .. } => row_in_view,
            Earlier::Failed { .. } => row_in_view && !was_in_view,
            Earlier::None | Earlier::Loading { .. } => false,
        };
        if ask { self.subagent_fetch() } else { None }
    }

    /// A press on the shown subagent's failed Earlier row: asks again.
    pub fn subagent_retry(&self) -> Option<(ThreadId, Fetch)> {
        match &self.subagent_earlier() {
            Earlier::Failed { .. } => self.subagent_fetch(),
            Earlier::None | Earlier::Available { .. } | Earlier::Loading { .. } => None,
        }
    }

    fn subagent_fetch(&self) -> Option<(ThreadId, Fetch)> {
        let thread = self.threads.shown().thread()?;
        let window = self.threads.pages.window()?;
        // The main conversation's fetch says whether one can go now.
        self.fetch_allowed().then_some((thread, Fetch { before: window.from, max_bytes: PAGE_BYTES }))
    }

    /// A fetch of subagent `thread`'s older entries was answered: its row
    /// says so, when that subagent still shows.
    pub(super) fn subagent_fetched(&mut self, thread: ThreadId, outcome: Result<(), super::ReplyError>) {
        if self.threads.shown() == Shown::Child(thread) {
            self.threads.pages.fetched(outcome);
        }
    }

    /// A fetch of subagent `thread`'s older entries couldn't go, for `why`.
    pub(super) fn subagent_fetch_failed(&mut self, thread: ThreadId, why: SharedString) {
        if self.threads.shown() == Shown::Child(thread) {
            self.threads.pages.failed(why);
        }
    }

    /// The pending permission requests of the conversation shown, for the
    /// zone's buttons and focus stops.
    pub fn shown_pending_permissions(&self) -> Vec<(EntryId, Vec<SharedString>)> {
        self.shown_list().facts().pending.iter().map(|(id, pending)| (*id, pending.buttons.clone())).collect()
    }

    /// Whether choosing `option` answers permission request `entry` of the
    /// conversation shown; for a subagent's, its thread, which the answer
    /// names.
    pub fn answer_shown(&self, entry: EntryId, option: &str) -> Option<Option<ThreadId>> {
        match self.threads.shown() {
            Shown::Main => self.answer(entry, option).then_some(None),
            Shown::Child(thread) => {
                let pending = self.threads.list().facts().pending.get(&entry);
                let offered = pending.is_some_and(|pending| pending.buttons.iter().any(|id| id == option));
                (offered && self.can_send()).then_some(Some(thread))
            }
        }
    }

    /// Whether choosing `option` answers subagent `thread`'s pending request
    /// `entry`, as the main conversation draws it (decision 4): the request
    /// is held, offers the option, and a request can be sent.
    pub fn answer_ask(&self, thread: ThreadId, entry: EntryId, option: &str) -> bool {
        let offered = self.threads.ask_rows().iter().any(|row| {
            row.thread == thread
                && row.entry == entry
                && matches!(&row.block.body, super::blocks::BlockBody::Permission { options, .. } if options.iter().any(|o| o.id.as_ref() == option))
        });
        offered && self.can_send()
    }

    /// What the copy button of item `item` of subagent `thread`'s request
    /// `entry`'s call detail copies (decision 4).
    pub fn ask_copy_text(&self, thread: ThreadId, entry: EntryId, item: usize) -> Option<String> {
        let row = self.threads.ask_rows().iter().find(|row| row.thread == thread && row.entry == entry)?;
        row.copy_text(item).map(str::to_string)
    }

    /// The subagents' pending requests as the main conversation draws them,
    /// oldest first.
    pub fn ask_rows(&self) -> &[AskRow] {
        self.threads.ask_rows()
    }

    /// The main list's item subagent `thread`'s request `entry` is drawn as:
    /// one of those after the list's blocks. `None` once it is settled.
    pub fn ask_item(&self, thread: ThreadId, entry: EntryId) -> Option<usize> {
        let at = self.tail_now().iter().position(|item| match item {
            TailItem::Ask { thread: own, entry: id, .. } => (*own, *id) == (thread, entry),
            TailItem::Working | TailItem::Step(..) => false,
        })?;
        Some(self.blocks_of(Which::Main).len() + at)
    }

    /// The tasks Stop Background Task… lists: each the agent can stop now,
    /// running or paused, in the agent's order.
    pub fn stoppable_tasks(&self) -> Vec<&BackgroundTask> {
        self.threads.tasks().iter().filter(|task| super::sheet::can_stop(task)).collect()
    }

    /// Which background-work commands the palette lists now.
    pub fn background_actions(&self) -> super::background::BackgroundActions {
        let goal = super::goal::goal_actions(self.goal());
        super::background::BackgroundActions {
            back: self.shown() != Shown::Main,
            subagents: !self.subagents().is_empty(),
            stop_task: !self.stoppable_tasks().is_empty(),
            pause_goal: goal.contains(&GoalAction::Pause),
            resume_goal: goal.contains(&GoalAction::Resume),
            clear_goal: goal.contains(&GoalAction::Clear),
        }
    }

    /// The task the agent can stop now whose call is tool entry `entry` of
    /// the conversation shown: its sheet's footer offers Stop (decision
    /// 10).
    pub fn call_task(&self, entry: EntryId) -> Option<String> {
        self.call_tasks(entry).find(|task| super::sheet::can_stop(task)).map(|task| task.id.clone())
    }

    /// The tasks whose call is tool entry `entry` of the conversation shown.
    fn call_tasks(&self, entry: EntryId) -> impl Iterator<Item = &BackgroundTask> {
        let log = self.threads.shown().thread();
        self.threads.tasks().iter().filter(move |task| task.thread == log && task.call == Some(entry))
    }

    /// What the sheet of tool entry `entry` of the conversation shown says
    /// of the background task it started, naming the conversation that owns
    /// it ([`super::sheet::task_words`]); `None` for a call with no task.
    pub(super) fn call_task_words(&self, entry: EntryId) -> Option<String> {
        self.call_tasks(entry).next().map(|task| super::sheet::task_words(task, self.task_owner(task)))
    }

    /// The conversation that owns `task`, by name: `Main conversation` for
    /// one whose subagent isn't held.
    fn task_owner(&self, task: &BackgroundTask) -> &str {
        task.thread
            .and_then(|thread| record(self.threads.children(), thread))
            .map_or(super::background::MAIN_CONVERSATION, |child| child.name.as_str())
    }

    /// Task `id`'s own sheet, while the session holds the task.
    pub fn task_sheet(&self, id: &str) -> Option<super::sheet::TaskSheet> {
        let task = self.threads.task(id)?;
        Some(super::sheet::task_sheet(task, self.task_owner(task)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::ChildEnd;

    fn child(thread: u32, parent: Option<u32>, name: &str) -> Child {
        Child {
            thread: ThreadId(thread),
            parent: parent.map(ThreadId),
            name: name.into(),
            task: String::new(),
            call: None,
            state: ChildState::Running,
        }
    }

    fn blocked(mut child: Child) -> Child {
        child.state = ChildState::Blocked;
        child
    }

    /// The menu's order: each subagent below its parent, children in the
    /// order they started; a parent the session doesn't hold, or a loop,
    /// loses no record.
    #[test]
    fn the_tree_puts_each_subagent_under_its_parent_and_loses_none() {
        let named = |rows: Vec<(&Child, usize)>| rows.into_iter().map(|(child, depth)| format!("{depth}{}", child.name)).collect::<Vec<_>>();
        let children = [child(1, None, "a"), child(2, None, "b"), child(3, Some(1), "c"), child(4, Some(3), "d"), child(5, Some(1), "e")];
        assert_eq!(named(tree(&children)), ["0a", "1c", "2d", "1e", "0b"]);
        let orphan = [child(2, Some(9), "b")];
        assert_eq!(named(tree(&orphan)), ["0b"], "a parent the session doesn't hold: one of main's");
        let looped = [child(1, Some(2), "a"), child(2, Some(1), "b"), child(3, Some(3), "c")];
        assert_eq!(named(tree(&looped)), ["0a", "0b", "0c"], "a loop loses none");
        assert!(tree(&[]).is_empty());
    }

    /// The trim marker (decision 7) counts the log's drops, and only while
    /// nothing earlier can be fetched.
    #[test]
    fn the_trim_marker_counts_the_drops_only_when_nothing_earlier_can_be_fetched() {
        let window = Some(Window { from: EntryId(143), earlier: 4 });
        assert_eq!(trim_marker(None, 142), Some(142));
        assert_eq!(trim_marker(None, 1), Some(1));
        assert_eq!(trim_marker(None, 0), None, "nothing was trimmed");
        assert_eq!(trim_marker(window, 142), None, "earlier entries can still be fetched: the Earlier row says so");
        assert_eq!(trim_marker_words(142), "142 earlier entries trimmed");
        assert_eq!(trim_marker_words(1), "1 earlier entry trimmed");
    }

    /// Sixty-four subagents in one chain and 64 in one fan are each 64
    /// rows, without running a stack out.
    #[test]
    fn the_tree_of_sixty_four_is_sixty_four() {
        let chain: Vec<Child> = (1..=64).map(|n| child(n, (n > 1).then(|| n - 1), "s")).collect();
        let rows = tree(&chain);
        assert_eq!((rows.len(), rows[63].1), (64, 63));
        let fan: Vec<Child> = (1..=64).map(|n| child(n, (n > 1).then_some(1), "s")).collect();
        assert_eq!(tree(&fan).len(), 64);
    }

    /// The spec's stepping: from main Next the first, then the next, then
    /// staying put; Previous from main the newest, staying put at the first.
    #[test]
    fn next_and_previous_step_in_start_order_and_stay_put_at_the_ends() {
        let children = [child(1, None, "a"), child(2, None, "b")];
        let one = Shown::Child(ThreadId(1));
        let two = Shown::Child(ThreadId(2));
        assert_eq!(step(&children, Shown::Main, Step::Next), one);
        assert_eq!(step(&children, one, Step::Next), two);
        assert_eq!(step(&children, two, Step::Next), two);
        assert_eq!(step(&children, Shown::Main, Step::Previous), two);
        assert_eq!(step(&children, two, Step::Previous), one);
        assert_eq!(step(&children, one, Step::Previous), one);
        assert_eq!(step(&[], Shown::Main, Step::Next), Shown::Main);
    }

    /// Any held subagent can show, ended ones too, and main always; one the
    /// session no longer holds can't, and takes the zone that shows it back.
    #[test]
    fn a_held_subagent_shows_and_a_gone_one_goes_back_to_main() {
        let mut ended = child(2, None, "b");
        ended.state = ChildState::Ended { end: ChildEnd::Completed };
        let children = [child(1, None, "a"), ended];
        for thread in [1, 2] {
            assert!(can_show(&children, Shown::Child(ThreadId(thread))), "{thread}");
            assert!(!shown_went(&children, Shown::Child(ThreadId(thread))), "{thread}");
        }
        let gone = Shown::Child(ThreadId(3));
        assert!(!can_show(&children, gone) && shown_went(&children, gone));
        assert!(can_show(&[], Shown::Main) && !shown_went(&[], Shown::Main));
    }

    /// Task 5.1, through the zone's model: showing a subagent sends its
    /// watch; its page and events land in a list of its own, the shown
    /// one, which the dump lists after the background lines; main shows
    /// its own again.
    #[test]
    fn a_shown_subagents_page_and_events_fold_into_its_own_list() {
        use super::super::harness::{DUMP_NOW, Zone, added, agent, found, linux, user};
        use crate::agent::transcript::Event;
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), Event::Child { child: child(3, None, "Explore") }]);
        assert_eq!(zone.model.subagents().len(), 1);
        let explore = Shown::Child(ThreadId(3));
        assert_eq!(zone.model.show(explore), ShowStep::Watch(Some(ThreadId(3))));
        assert_eq!(zone.model.show(explore), ShowStep::Stay, "already shown");
        assert_eq!(zone.model.shown_entries(), None, "the page hasn't come");
        assert_eq!(zone.model.rewatch(), Some(ThreadId(3)));

        let fold = |zone: &mut Zone| {
            let (thread, changes) = zone.shared.take_thread_changes().expect("the watched copy changed");
            let (_, transcript) = zone.shared.thread().expect("watched");
            let copy = zone.model.copy_thread_changes(thread, transcript, changes).expect("shown");
            zone.model.absorb_thread(copy);
        };
        zone.shared.watch_page(ThreadId(3), &[added(1, agent("child says")).to_value()]).unwrap();
        fold(&mut zone);
        zone.shared.apply_thread(ThreadId(3), &[added(2, agent("and more")).to_value()]).unwrap();
        fold(&mut zone);
        let texts = |zone: &Zone| -> Vec<String> {
            zone.model.shown_entries().unwrap_or_default().iter().map(|(_, entry)| format!("{entry:?}")).collect()
        };
        let shown = texts(&zone);
        assert_eq!(shown.len(), 2, "{shown:?}");
        assert!(shown[0].contains("child says") && shown[1].contains("and more"), "{shown:?}");

        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- shown thread=3 name=\"Explore\"\n"), "{dump}");
        assert!(dump.contains("--- child thread=3 parent=main name=\"Explore\" state=running\n"), "{dump}");
        assert!(dump.contains("child says"), "the shown subagent's entries: {dump}");
        assert!(!dump.contains("\"go\""), "not main's: {dump}");

        assert_eq!(zone.model.show(Shown::Main), ShowStep::Watch(None));
        let main = texts(&zone);
        assert_eq!(main.len(), 1);
        assert!(main[0].contains("go"), "{main:?}");
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- shown main\n"), "{dump}");
        assert_eq!(zone.model.rewatch(), None);
    }

    /// Task 4.5 (decision 7), through the zone's model: the trim marker's
    /// count is what the shown subagent's log lost, when its page held
    /// everything kept (a live trim moves it), and none while earlier
    /// entries can still be fetched; the dump says it as `--- trimmed`.
    #[test]
    fn the_trim_marker_follows_the_shown_subagents_page_and_live_trims() {
        use super::super::harness::{DUMP_NOW, Zone, added, agent, found, linux};
        use crate::agent::transcript::Event;
        let mut zone = Zone::ready();
        zone.feed(&[Event::Child { child: child(3, None, "Explore") }]);
        let thread = ThreadId(3);
        zone.model.show(Shown::Child(thread));
        let fold = |zone: &mut Zone| {
            let (thread, changes) = zone.shared.take_thread_changes().expect("the watched copy changed");
            let (_, transcript) = zone.shared.thread().expect("watched");
            let copy = zone.model.copy_thread_changes(thread, transcript, changes).expect("shown");
            zone.model.absorb_thread(copy);
        };
        // A page that trimmed two entries away, all that is kept held.
        let page: Vec<_> =
            [added(1, agent("one")), added(2, agent("two")), added(3, agent("three")), Event::Trimmed { through: EntryId(2), dropped: 2 }]
                .iter()
                .map(Event::to_value)
                .collect();
        zone.shared.watch_page(thread, &page).unwrap();
        fold(&mut zone);
        assert_eq!(zone.model.subagent_trimmed(), Some(2), "two entries trimmed, none earlier to fetch");
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(dump.contains("--- trimmed count=2\n"), "{dump}");
        // A live trim adds to it.
        zone.shared.apply_thread(thread, &[added(4, agent("four")).to_value(), Event::Trimmed { through: EntryId(3), dropped: 1 }.to_value()]).unwrap();
        fold(&mut zone);
        assert_eq!(zone.model.subagent_trimmed(), Some(3), "a live trim moves the count");
        // Main shown, or no trim: no marker.
        zone.model.show(Shown::Main);
        assert_eq!(zone.model.subagent_trimmed(), None);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(!dump.contains("--- trimmed"), "{dump}");
        // With earlier entries still to fetch the Earlier row speaks and no
        // marker shows: `trim_marker`'s own test holds that case.
    }

    /// The dump describes what is drawn: while a subagent is shown neither
    /// the prompt input nor the predicted prompt's button is (decision 13),
    /// so neither is its `--- prompt` or `--- suggestion` line; with main
    /// shown again both come back.
    #[test]
    fn a_shown_subagents_dump_has_no_prompt_or_suggestion_line() {
        use super::super::harness::{DUMP_NOW, Zone, found, linux};
        use crate::agent::transcript::Event;
        let mut zone = Zone::ready();
        zone.feed(&[
            Event::Child { child: child(3, None, "Explore") },
            Event::Suggested { text: Some("Run the tests".into()) },
        ]);
        let dump = |zone: &Zone| zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let main = dump(&zone);
        assert!(main.contains("--- prompt status=ready\n"), "{main}");
        assert!(main.contains("--- suggestion \"Run the tests\"\n"), "{main}");

        zone.model.show(Shown::Child(ThreadId(3)));
        let shown = dump(&zone);
        assert!(shown.contains("--- shown thread=3 name=\"Explore\"\n"), "{shown}");
        assert!(!shown.contains("--- prompt "), "{shown}");
        assert!(!shown.contains("--- suggestion "), "{shown}");

        zone.model.show(Shown::Main);
        let main = dump(&zone);
        assert!(main.contains("--- prompt status=ready\n"), "{main}");
        assert!(main.contains("--- suggestion \"Run the tests\"\n"), "{main}");
    }

    /// Task 5.1: the shown subagent whose record goes takes the zone back
    /// to main with the entity told to end the watch; a refused watch goes
    /// back too.
    #[test]
    fn a_shown_subagent_that_goes_takes_the_zone_back_to_main() {
        use super::super::harness::Zone;
        use crate::agent::transcript::Event;
        let mut zone = Zone::ready();
        zone.feed(&[Event::Child { child: child(1, None, "a") }]);
        zone.model.show(Shown::Child(ThreadId(1)));
        let absorbed = zone.feed(&[Event::Cleared { through: EntryId(1), listed: false }]);
        assert!(absorbed.unwatch);
        assert_eq!(zone.model.shown(), Shown::Main);
        assert_eq!(zone.model.show(Shown::Child(ThreadId(1))), ShowStep::Stay, "a gone one stays unshown");
        assert_eq!(zone.model.shown(), Shown::Main);

        zone.feed(&[Event::Child { child: child(2, None, "b") }]);
        assert_eq!(zone.model.step_subagent(Step::Previous), ShowStep::Watch(Some(ThreadId(2))), "the newest");
        assert!(!zone.model.watch_refused(ThreadId(1), "not this one".into()), "another subagent's refusal");
        assert!(zone.model.watch_refused(ThreadId(2), "the core has no subagent 2".into()));
        assert_eq!((zone.model.shown(), zone.model.refusal.as_deref()), (Shown::Main, Some("the core has no subagent 2")));
    }

    /// Task 5.4 (decision 13): the dump's subagent, task and goal lines,
    /// each optional field only when set; none without background work.
    #[test]
    fn the_dump_lists_the_subagents_tasks_and_goal() {
        use super::super::harness::{DUMP_NOW, Zone, found, linux};
        use crate::agent::transcript::{ChildEnd, Event, GoalStatus, TaskKind, TaskState};
        let mut zone = Zone::ready();
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        assert!(
            !dump.contains("--- shown")
                && !dump.contains("--- task")
                && !dump.contains("--- goal")
                && !dump.contains("--- background"),
            "{dump}"
        );
        let mut nested = child(2, Some(1), "code-reviewer");
        nested.call = Some(EntryId(4));
        nested.state = ChildState::Ended { end: ChildEnd::Other { name: "merged".into() } };
        let task = BackgroundTask {
            id: "ping".into(),
            thread: Some(ThreadId(1)),
            name: "ping".into(),
            kind: TaskKind::Shell,
            description: None,
            summary: None,
            output: None,
            call: Some(EntryId(6)),
            state: TaskState::Paused,
            stoppable: true,
        };
        let goal = Goal {
            objective: "Ship it".into(),
            status: GoalStatus::Active,
            tokens: Some(6149),
            budget: None,
            seconds: Some(17),
            actions: Vec::new(),
        };
        zone.feed(&[
            Event::Child { child: blocked(child(1, None, "Explore")) },
            Event::Child { child: nested },
            Event::Task { task },
            Event::Goal { goal: Some(goal) },
        ]);
        let dump = zone.model.describe(1, true, &found(&zone.model), &linux, DUMP_NOW);
        let wanted = [
            "--- shown main\n",
            "--- child thread=1 parent=main name=\"Explore\" state=blocked\n",
            "--- child thread=2 parent=1 name=\"code-reviewer\" state=other:merged call=4\n",
            "--- task id=\"ping\" kind=shell state=paused thread=1 call=6\n",
            "--- goal status=active tokens=6149 seconds=17 objective=\"Ship it\"\n",
            // The line and its menus, by `breadcrumb-conversation-item:N`'s
            // and `breadcrumb-tasks-item:N`'s index among the entries: 1 is
            // the `Subagents` label, 0 the tasks' `Explore` heading.
            "--- line conversation=\"Main conversation\" menu tasks=\"1 task\"\n",
            "--- menu conversation\n",
            "--- menu-item conversation 0 \"Main conversation\" checked\n",
            "--- menu-item conversation 2 \"Explore\" mark=\"Waiting for approval\"\n",
            // The ended `code-reviewer` is behind the last row, which the
            // second list (`-all`) turns into `Hide finished`
            // (`agents-menus-hide-finished`).
            "--- menu-item conversation 4 \"Show 1 finished\" keeps-open\n",
            "--- menu conversation-all\n",
            "--- menu-item conversation-all 0 \"Main conversation\" checked\n",
            "--- menu-item conversation-all 3 \"code-reviewer\" indent=1 mark=\"merged\"\n",
            "--- menu-item conversation-all 5 \"Hide finished\" keeps-open\n",
            "--- menu tasks\n",
            "--- menu-item tasks 1 \"ping\" description=\"paused · shell\"\n",
        ];
        for line in wanted {
            assert!(dump.contains(line), "{line:?} in {dump}");
        }
        assert!(!dump.contains("--- menu tasks-all"), "nothing ended in the tasks menu: {dump}");
        assert!(!dump.contains("menu-item conversation 3"), "the folded menu hides the ended one: {dump}");
        let agent = dump.find("--- agent").unwrap();
        assert!(agent < dump.find("--- shown").unwrap(), "after the agent's line");
    }

    /// Task 5.4 (decision 10): a task with a call opens that call's sheet
    /// in the conversation it came on; one without opens its own sheet,
    /// which closes when the task goes.
    #[test]
    fn a_task_opens_its_calls_sheet_in_its_conversation_or_its_own() {
        use super::super::harness::{Zone, added, tool_entry};
        use crate::agent::transcript::{Event, TaskKind, TaskState, ToolStatus};
        let tool = |status| tool_entry("c1", status, Vec::new());
        let task = |id: &str, thread: Option<u32>, call: Option<u64>| BackgroundTask {
            id: id.into(),
            thread: thread.map(ThreadId),
            name: id.into(),
            kind: TaskKind::Shell,
            description: None,
            summary: None,
            output: None,
            call: call.map(EntryId),
            state: TaskState::Running,
            stoppable: true,
        };
        let mut zone = Zone::ready();
        zone.feed(&[
            added(1, tool(ToolStatus::Completed)),
            Event::Child { child: child(2, None, "Explore") },
            Event::Task { task: task("main", None, Some(1)) },
            Event::Task { task: task("theirs", Some(2), Some(5)) },
            Event::Task { task: task("workflow", None, None) },
        ]);
        assert_eq!(zone.model.open_task("main"), Some(ShowStep::Stay));
        assert_eq!(zone.model.sheet(), ZoneSheet::Tool { entry: EntryId(1) });
        assert_eq!(zone.model.open_task("workflow"), Some(ShowStep::Stay));
        assert_eq!(zone.model.sheet(), ZoneSheet::Task { id: "workflow".into() });
        assert_eq!(zone.model.open_task("gone"), None);
        assert_eq!(zone.model.open_task("theirs"), Some(ShowStep::Watch(Some(ThreadId(2)))));
        assert_eq!(zone.model.sheet(), ZoneSheet::Tool { entry: EntryId(5) }, "waits for the page");
        assert_eq!(zone.model.show(Shown::Main), ShowStep::Watch(None));
        assert_eq!(zone.model.sheet(), ZoneSheet::Closed, "the subagent's sheet closes with it");

        zone.model.open_task("workflow");
        zone.feed(&[Event::TaskRemoved { id: "workflow".into() }]);
        assert_eq!(zone.model.sheet(), ZoneSheet::Closed, "its task went");
    }

    fn asked(thread: u32, entry: u64, title: &str) -> crate::agent::transcript::Event {
        crate::agent::transcript::Event::Asked(Box::new(Ask {
            thread: ThreadId(thread),
            entry: EntryId(entry),
            request: Entry::Permission { call: None, title: title.into(), options: Vec::new(), outcome: None, description: None, asks: None },
            call: None,
        }))
    }

    /// Each waiting request's item is its place after the main list's
    /// blocks, oldest first, and moves up as an older one settles; a settled
    /// one, or another subagent's entry of the same number, has none.
    #[test]
    fn a_waiting_requests_item_follows_the_lists_blocks() {
        use super::super::harness::{Zone, added, user};
        use crate::agent::transcript::Event;
        let mut zone = Zone::ready();
        zone.feed(&[added(1, user("go")), Event::Child { child: child(1, None, "a") }, Event::Child { child: child(2, None, "b") }]);
        zone.feed(&[asked(2, 4, "first"), asked(1, 4, "second")]);
        let blocks = zone.model.blocks_of(Which::Main).len();
        let item = |zone: &Zone, thread| zone.model.ask_item(ThreadId(thread), EntryId(4));
        assert_eq!((item(&zone, 2), item(&zone, 1), item(&zone, 3)), (Some(blocks), Some(blocks + 1), None));
        zone.feed(&[Event::AskSettled { thread: ThreadId(2), entry: EntryId(4) }]);
        assert_eq!((item(&zone, 2), item(&zone, 1)), (None, Some(blocks)));
    }

    /// A task's, a goal's, or a subagent's change renders none of the
    /// requests that wait, sixteen or not; a request settled renders none of
    /// the others, and a new one itself alone.
    #[test]
    fn a_background_event_renders_no_waiting_request_again() {
        use super::super::asks::rendered;
        use super::super::harness::Zone;
        use crate::agent::transcript::{Event, TaskKind, TaskState};
        let mut zone = Zone::ready();
        zone.feed(&(1..=17).map(|thread| Event::Child { child: child(thread, None, "a") }).collect::<Vec<_>>());
        zone.feed(&(1..=16).map(|thread| asked(thread, 4, "npm test")).collect::<Vec<_>>());
        let rows = zone.model.ask_rows().to_vec();
        assert_eq!(rows.len(), 16);
        let task = |summary: &str| BackgroundTask {
            id: "ping".into(),
            thread: None,
            name: "ping".into(),
            kind: TaskKind::Shell,
            description: None,
            summary: Some(summary.into()),
            output: None,
            call: None,
            state: TaskState::Running,
            stoppable: true,
        };
        let steps = [
            Event::Task { task: task("one") },
            Event::Task { task: task("two") },
            Event::Child { child: blocked(child(3, None, "a")) },
            Event::Goal { goal: None },
            Event::TaskRemoved { id: "ping".into() },
        ];
        for event in steps {
            zone.feed(std::slice::from_ref(&event));
            assert_eq!(rendered(&rows, zone.model.ask_rows()), 0, "{event:?}");
            assert_eq!(zone.model.ask_rows(), rows, "{event:?}");
        }
        zone.feed(&[Event::AskSettled { thread: ThreadId(1), entry: EntryId(4) }]);
        assert_eq!((zone.model.ask_rows().len(), rendered(&rows, zone.model.ask_rows())), (15, 0));
        zone.feed(&[asked(17, 4, "ls")]);
        assert_eq!((zone.model.ask_rows().len(), rendered(&rows, zone.model.ask_rows())), (16, 1));
    }

    /// Only `Blocked` waits.
    #[test]
    fn only_a_blocked_subagent_waits() {
        assert!(waits(&blocked(child(1, None, "a"))));
        assert!(!waits(&child(1, None, "a")));
        let mut ended = child(1, None, "a");
        ended.state = ChildState::Ended { end: ChildEnd::Failed };
        assert!(!waits(&ended));
    }

    /// A press on each kind of line, with and without something to show
    /// (decisions 6 and 7): a backgrounded line opens its task's sheet
    /// until its call has output, and nothing before its task is known.
    #[test]
    fn a_press_on_a_line_opens_what_it_can() {
        use crate::agent::tool::RowState;
        use brindle_ui::TraceStatus;
        use LinePress::{CallSheet, Conversation, Nothing, TaskSheet};
        let background = |task: Option<&str>| {
            ToolLine::Background(BackgroundLine {
                status: TraceStatus::Running,
                description: Some("in background".into()),
                task: task.map(str::to_string),
            })
        };
        let subagent = ToolLine::Subagent(SubagentLine { thread: ThreadId(4), status: TraceStatus::Running, description: None });
        let messaged = ToolLine::Messaged { thread: ThreadId(4), name: "lister".into(), task: None };
        let rows = [
            (ToolLine::Own, RowState::Closed, CallSheet),
            (ToolLine::Own, RowState::WithPermission, Nothing),
            (ToolLine::Own, RowState::Nothing, Nothing),
            (subagent.clone(), RowState::Closed, Conversation(ThreadId(4))),
            (subagent, RowState::Nothing, Conversation(ThreadId(4))),
            (messaged.clone(), RowState::Closed, Conversation(ThreadId(4))),
            (messaged.clone(), RowState::Nothing, Conversation(ThreadId(4))),
            (messaged, RowState::WithPermission, Conversation(ThreadId(4))),
            (background(Some("t1")), RowState::Closed, CallSheet),
            (background(Some("t1")), RowState::Nothing, TaskSheet("t1".into())),
            (background(Some("t1")), RowState::WithPermission, TaskSheet("t1".into())),
            (background(None), RowState::Closed, CallSheet),
            (background(None), RowState::Nothing, Nothing),
        ];
        for (line, row, want) in rows {
            assert_eq!(line.press(row), want, "{line:?} {row:?}");
        }
    }
    /// `agents-subagent-spawn-line` decision 7 through the zone's model: a
    /// press on either line, and on a SendMessage row drawn as a Messaged
    /// line, shows the subagent, also one that ended and one a rewind left
    /// behind (its start entry cut, its record held).
    #[test]
    fn a_press_on_a_subagent_line_shows_the_subagent_even_when_it_ended_or_a_rewind_cut_its_start() {
        use super::super::harness::{Zone, added, agent, sending, user};
        use super::super::BlockBody;
        use crate::agent::tool::RowState;
        use crate::agent::transcript::{Entry, Event, ToolStatus};
        let mut zone = Zone::ready();
        let mut ended = child(1, None, "lister");
        ended.state = ChildState::Ended { end: ChildEnd::Completed };
        zone.feed(&[
            added(1, user("go")),
            Event::Child { child: ended },
            added(2, sending("c1", 1, "Now count them")),
            added(3, sending("c2", 1, "Then sort them")),
            added(4, Entry::SubagentMessage { thread: ThreadId(1), task: None }),
            added(5, Entry::Subagent { thread: ThreadId(1) }),
            added(6, agent("ok")),
        ]);
        zone.feed(&[Event::Rewound { from: EntryId(5) }]);
        let status = (ToolStatus::Completed, false, false);
        let row = zone.model.tool_line(Which::Main, EntryId(2), status);
        assert_eq!(row.press(RowState::Closed), LinePress::Conversation(ThreadId(1)), "the call's row, drawn as the line");
        zone.model.toggle_step_group(EntryId(2));
        let standalone = zone.model.blocks().iter().find(|block| block.entry == EntryId(4)).expect("the standalone line");
        assert!(matches!(&standalone.body, BlockBody::SubagentMessage { thread, .. } if *thread == ThreadId(1)));
        assert!(zone.model.blocks().iter().all(|block| block.entry != EntryId(5)), "the rewind cut the start");
        assert_eq!(zone.model.show(Shown::Child(ThreadId(1))), ShowStep::Watch(Some(ThreadId(1))), "an ended subagent shows");
        assert_eq!(zone.model.show(Shown::Child(ThreadId(9))), ShowStep::Stay, "a thread with no record doesn't");
    }
}
