//! Subagent conversations in an agent zone (OpenSpec change
//! `agents-air-background-work`, decision 13): which conversation the zone
//! shows, the breadcrumb's trail to it with each item's attention (gap
//! G26), Next and Previous Subagent, the way back to the main conversation
//! when a shown subagent's record or log goes. The [`Threads`] part holds
//! the session's subagents, background tasks and goal as the main
//! transcript last had them, the shown conversation, and the shown
//! subagent's copy with its paging; the view reads the shown subagent's
//! list through [`Which`].
//!
//! A whole pure module (`fcis R1`–`R3`): plain values in and out.

use gpui::SharedString;

use crate::agent::markdown::PartPlace;
use crate::agent::shared::Changes;
use crate::agent::tool::{self, BackgroundLine, SubagentLine};
use crate::agent::transcript::{
    BackgroundTask, Child, ChildLog, ChildState, Entry, EntryId, Goal, GoalAction, PAGE_BYTES, ThreadId, ToolStatus, Transcript,
    Window,
};

use super::attention::WorkingRow;
use super::list::change::{Copied, Due};
use super::list::{ChatList, Context};
use super::paging::{Earlier, Fetch, Pages};
use super::{Block, ChatModel, Splice, TailItem, ZoneSheet};

/// What the zone says when a subagent's log is gone: its record stays, but
/// nothing of its conversation can show.
pub const LOG_DROPPED: &str = "This subagent's conversation was too long to keep";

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

/// One item of the breadcrumb's trail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Crumb {
    /// A conversation the trail shows on a press: the directory, standing
    /// for the main conversation, or an ancestor of the shown subagent.
    /// `waiting` while that conversation holds a pending permission request
    /// (gap G26), which it can only while it isn't shown.
    Link { label: String, shows: Shown, waiting: bool },
    /// The ancestors between the directory and the shown subagent's parent,
    /// past three items.
    Ellipsis,
    /// The shown conversation.
    Page { label: String },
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

/// Subagent `thread` and the subagents it was started under, outermost
/// first; empty when the session holds no record of it. A parent the
/// session doesn't hold ends the line there, and so does a loop, which a
/// correct server never sends.
fn ancestry(children: &[Child], thread: ThreadId) -> Vec<&Child> {
    let mut line = Vec::new();
    let mut next = Some(thread);
    while let Some(thread) = next {
        let Some(child) = record(children, thread) else { break };
        if line.len() >= children.len() || line.iter().any(|seen: &&Child| seen.thread == thread) {
            break;
        }
        line.push(child);
        next = child.parent;
    }
    line.reverse();
    line
}

/// How deep subagent `thread` is: 0 when the main conversation started it,
/// one more for each subagent it was started under.
pub fn depth(children: &[Child], thread: ThreadId) -> usize {
    ancestry(children, thread).len().saturating_sub(1)
}

/// The breadcrumb's trail (decision 13): the directory alone while the main
/// conversation shows; else the directory, the shown subagent's ancestors
/// as links and the subagent as the current page, with the items between
/// the directory and the subagent's parent one ellipsis past three items.
/// `main_waits`: the main conversation holds a pending permission request.
pub fn trail(directory: &str, children: &[Child], shown: Shown, main_waits: bool) -> Vec<Crumb> {
    let line = match shown {
        Shown::Main => Vec::new(),
        Shown::Child(thread) => ancestry(children, thread),
    };
    let Some((own, ancestors)) = line.split_last() else {
        return vec![Crumb::Page { label: directory.to_string() }];
    };
    let mut crumbs = vec![Crumb::Link { label: directory.to_string(), shows: Shown::Main, waiting: main_waits }];
    let link = |child: &Child| Crumb::Link { label: child.name.clone(), shows: Shown::Child(child.thread), waiting: waits(child) };
    match ancestors.split_last() {
        Some((parent, _)) if ancestors.len() > 1 => {
            crumbs.push(Crumb::Ellipsis);
            crumbs.push(link(parent));
        }
        Some(_) | None => crumbs.extend(ancestors.iter().map(|child| link(child))),
    }
    crumbs.push(Crumb::Page { label: own.name.clone() });
    crumbs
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

/// What choosing a conversation does (decision 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Showing {
    /// The zone shows it.
    Show(Shown),
    /// The zone stays as it is, saying why when it says anything: a
    /// subagent whose log is gone shows [`LOG_DROPPED`]; one the session no
    /// longer holds, nothing.
    Stay(Option<&'static str>),
}

/// What choosing `target` does, among the session's `children`.
pub fn choose(children: &[Child], target: Shown) -> Showing {
    let Shown::Child(thread) = target else { return Showing::Show(Shown::Main) };
    match record(children, thread).map(|child| child.log) {
        Some(ChildLog::Kept) => Showing::Show(target),
        Some(ChildLog::Dropped) => Showing::Stay(Some(LOG_DROPPED)),
        None => Showing::Stay(None),
    }
}

/// The zone going back to the main conversation, and what it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Back {
    pub notice: Option<&'static str>,
}

/// Whether the zone goes back to the main conversation now: when the shown
/// subagent's record went (a clear), silently; when its log was dropped,
/// saying so.
pub fn follow(children: &[Child], shown: Shown) -> Option<Back> {
    let Shown::Child(thread) = shown else { return None };
    match record(children, thread).map(|child| child.log) {
        Some(ChildLog::Kept) => None,
        Some(ChildLog::Dropped) => Some(Back { notice: Some(LOG_DROPPED) }),
        None => Some(Back { notice: None }),
    }
}

/// What the main transcript says of the session's work beside its main
/// conversation, as an absorb copies it.
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundCopy {
    pub children: Vec<Child>,
    pub tasks: Vec<BackgroundTask>,
    pub goal: Option<Goal>,
}

impl BackgroundCopy {
    /// The copy of `transcript`'s.
    pub fn of(transcript: &Transcript) -> Self {
        Self { children: transcript.children().to_vec(), tasks: transcript.tasks().to_vec(), goal: transcript.goal().cloned() }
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
    shown: Shown,
    /// The shown subagent's conversation, as a list of its own: its
    /// number, so a page of another one never lands in it.
    copy: Option<(ThreadId, ChatList)>,
    /// The shown subagent's Earlier row, as its copy's window says.
    pages: Pages,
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
    /// goes back to the main conversation when [`follow`] says so.
    fn set(&mut self, copy: BackgroundCopy) -> Option<Back> {
        let BackgroundCopy { children, tasks, goal } = copy;
        self.children = children;
        self.tasks = tasks;
        self.goal = goal;
        let back = follow(&self.children, self.shown);
        if back.is_some() {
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

    /// The breadcrumb's trail, its root labelled `directory`.
    pub fn trail(&self, directory: &str) -> Vec<Crumb> {
        trail(directory, self.threads.children(), self.threads.shown(), self.main_waits())
    }

    /// Shows `target` when it can show ([`choose`]): the watch to send, or
    /// nothing, the notice line saying why a gone log can't show.
    pub fn show(&mut self, target: Shown) -> ShowStep {
        if target == self.threads.shown {
            return ShowStep::Stay;
        }
        match choose(self.threads.children(), target) {
            Showing::Show(shown) => {
                self.threads.shown = shown;
                self.threads.drop_copy();
                // A selection is the conversation's it was made in
                // (`agents-chat-selection`, decision 8): the subagent's went
                // with its copy, the main one's goes as it is left.
                self.list.clear_selection();
                // The sheet was the other conversation's.
                self.close_sheet();
                ShowStep::Watch(shown.thread())
            }
            Showing::Stay(notice) => {
                if let Some(notice) = notice {
                    self.refusal = Some(notice.into());
                }
                ShowStep::Stay
            }
        }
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
        let Some(call) = task.call else {
            self.list.close_rows();
            self.set_sheet(ZoneSheet::Task { id: id.to_string() });
            return Some(ShowStep::Stay);
        };
        let target = task.thread.map_or(Shown::Main, Shown::Child);
        let step = self.show(target);
        if self.threads.shown() != target {
            return None;
        }
        self.list.close_rows();
        self.set_sheet(ZoneSheet::Tool { entry: call });
        Some(step)
    }

    /// The main transcript's subagents, tasks and goal, copied (under the
    /// lock: [`ChatModel::copy_changes`]) when `changes` says they may have
    /// moved.
    pub(super) fn copy_background(transcript: &Transcript, changes: &Changes) -> Option<BackgroundCopy> {
        (changes.reset || changes.background_changed).then(|| BackgroundCopy::of(transcript))
    }

    /// Applies a copy of the background, outside the lock: `true` when the
    /// zone went back to the main conversation, so the entity ends the
    /// watch; the notice line says why a gone log can't show.
    pub(super) fn absorb_background(&mut self, copy: BackgroundCopy, reset: bool) -> bool {
        if reset {
            self.threads.main_reset();
        }
        let Some(back) = self.threads.set(copy) else { return false };
        self.close_sheet();
        if let Some(notice) = back.notice {
            self.refusal = Some(notice.into());
        }
        true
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
        Some(ThreadCopy { thread, changes, entries, window: transcript.window() })
    }

    /// The second half, outside the lock: the shown subagent's list takes
    /// the copy, and its Earlier row follows the copy's window. Drawn by
    /// the next [`ChatModel::draw_subagent`].
    pub fn absorb_thread(&mut self, copy: ThreadCopy) {
        let ThreadCopy { thread, changes, entries, window } = copy;
        if self.threads.shown() != Shown::Child(thread) {
            return;
        }
        let fresh = !matches!(&self.threads.copy, Some((held, _)) if *held == thread);
        if fresh {
            self.threads.copy = Some((thread, ChatList::default()));
        }
        if let Some((_, list)) = &mut self.threads.copy {
            list.absorb(&changes, entries);
        }
        self.threads.pages.follow(window, changes.reset, changes.prepended.is_some());
        // The sheet closes with its entry gone.
        self.sheet_follows();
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
        Context { start: None, thread: self.threads.shown().thread(), ..self.list_context() }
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
        if let Some(line) = tool::subagent_line(log, id, facts, self.threads.children()) {
            return ToolLine::Subagent(line);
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
    pub(super) fn subagent_turn_moved(&mut self) {
        if let Some((_, list)) = &mut self.threads.copy {
            list.turn_moved();
        }
    }

    /// The shown subagent's Earlier row.
    pub fn subagent_earlier(&self) -> Earlier {
        let thread = self.threads.shown().thread();
        let fetching = thread.is_some_and(|thread| self.ledger.holds(|sent| *sent == super::ledger::Sent::ThreadFetch(thread)));
        self.threads.pages.earlier(fetching)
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
        let log = self.threads.shown().thread();
        self.threads
            .tasks()
            .iter()
            .find(|task| task.thread == log && task.call == Some(entry) && super::sheet::can_stop(task))
            .map(|task| task.id.clone())
    }

    /// Task `id`'s own sheet, while the session holds the task.
    pub fn task_sheet(&self, id: &str) -> Option<super::sheet::TaskSheet> {
        self.threads.task(id).map(super::sheet::task_sheet)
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
            log: ChildLog::Kept,
        }
    }

    fn blocked(mut child: Child) -> Child {
        child.state = ChildState::Blocked;
        child
    }

    fn dropped(mut child: Child) -> Child {
        child.log = ChildLog::Dropped;
        child
    }

    fn link(label: &str, shows: Shown, waiting: bool) -> Crumb {
        Crumb::Link { label: label.into(), shows, waiting }
    }

    fn page(label: &str) -> Crumb {
        Crumb::Page { label: label.into() }
    }

    /// The main conversation's trail is the directory alone, as before
    /// this change.
    #[test]
    fn the_main_conversations_trail_is_the_directory() {
        assert_eq!(trail("api", &[child(1, None, "Explore")], Shown::Main, true), [page("api")]);
        // A subagent the session no longer holds reads as main.
        assert_eq!(trail("api", &[], Shown::Child(ThreadId(1)), false), [page("api")]);
    }

    /// A subagent's trail: the directory a link to main, the ancestors
    /// links, the subagent the page; past three items an ellipsis stands
    /// for the ancestors before the parent.
    #[test]
    fn a_subagents_trail_names_its_ancestors_and_cuts_past_three() {
        let children = [child(1, None, "a"), child(2, Some(1), "b"), child(3, Some(2), "c"), child(4, Some(3), "d")];
        let main = |waiting| link("api", Shown::Main, waiting);
        assert_eq!(trail("api", &children, Shown::Child(ThreadId(1)), false), [main(false), page("a")]);
        assert_eq!(
            trail("api", &children, Shown::Child(ThreadId(2)), false),
            [main(false), link("a", Shown::Child(ThreadId(1)), false), page("b")]
        );
        assert_eq!(
            trail("api", &children, Shown::Child(ThreadId(3)), false),
            [main(false), Crumb::Ellipsis, link("b", Shown::Child(ThreadId(2)), false), page("c")],
            "the spec's deep scenario: dir, …, b, c"
        );
        assert_eq!(
            trail("api", &children, Shown::Child(ThreadId(4)), false),
            [main(false), Crumb::Ellipsis, link("c", Shown::Child(ThreadId(3)), false), page("d")]
        );
    }

    /// G26: each item whose conversation waits and isn't shown says so; the
    /// shown one never does.
    #[test]
    fn a_waiting_ancestor_and_a_waiting_main_say_so() {
        let children = [blocked(child(1, None, "a")), blocked(child(2, Some(1), "b"))];
        assert_eq!(
            trail("api", &children, Shown::Child(ThreadId(2)), true),
            [link("api", Shown::Main, true), link("a", Shown::Child(ThreadId(1)), true), page("b")]
        );
    }

    /// A parent the session doesn't hold, or a loop, ends the line.
    #[test]
    fn a_missing_parent_or_a_loop_ends_the_line() {
        let orphan = [child(2, Some(9), "b")];
        assert_eq!(trail("api", &orphan, Shown::Child(ThreadId(2)), false), [link("api", Shown::Main, false), page("b")]);
        assert_eq!(depth(&orphan, ThreadId(2)), 0);
        let looped = [child(1, Some(2), "a"), child(2, Some(1), "b")];
        assert_eq!(depth(&looped, ThreadId(1)), 1);
        assert_eq!(depth(&[child(1, None, "a"), child(2, Some(1), "b")], ThreadId(2)), 1);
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

    /// Choosing a gone log says so and stays; a record that went stays
    /// silently; main always shows.
    #[test]
    fn choosing_a_dropped_log_says_why_and_stays() {
        let children = [child(1, None, "a"), dropped(child(2, None, "b"))];
        assert_eq!(choose(&children, Shown::Child(ThreadId(1))), Showing::Show(Shown::Child(ThreadId(1))));
        assert_eq!(choose(&children, Shown::Child(ThreadId(2))), Showing::Stay(Some(LOG_DROPPED)));
        assert_eq!(choose(&children, Shown::Child(ThreadId(3))), Showing::Stay(None));
        assert_eq!(choose(&[], Shown::Main), Showing::Show(Shown::Main));
    }

    /// A shown subagent whose record went goes back to main silently; one
    /// whose log was dropped says so; one still kept, or main, stays.
    #[test]
    fn a_gone_record_or_log_goes_back_to_main() {
        let one = Shown::Child(ThreadId(1));
        assert_eq!(follow(&[child(1, None, "a")], one), None);
        assert_eq!(follow(&[dropped(child(1, None, "a"))], one), Some(Back { notice: Some(LOG_DROPPED) }));
        assert_eq!(follow(&[], one), Some(Back { notice: None }));
        assert_eq!(follow(&[], Shown::Main), None);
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

    /// Task 5.1: the shown subagent whose log drops, or whose record goes,
    /// takes the zone back to main with the entity told to end the watch;
    /// a dropped log can't be chosen; a refused watch goes back too.
    #[test]
    fn a_shown_subagent_that_goes_takes_the_zone_back_to_main() {
        use super::super::harness::Zone;
        use crate::agent::transcript::Event;
        let mut zone = Zone::ready();
        zone.feed(&[Event::Child { child: child(1, None, "a") }, Event::Child { child: child(2, None, "b") }]);
        zone.model.show(Shown::Child(ThreadId(1)));
        let absorbed = zone.feed(&[Event::Child { child: dropped(child(1, None, "a")) }]);
        assert!(absorbed.unwatch);
        assert_eq!(zone.model.shown(), Shown::Main);
        assert_eq!(zone.model.refusal.as_deref(), Some(LOG_DROPPED));
        assert_eq!(zone.model.show(Shown::Child(ThreadId(1))), ShowStep::Stay, "a dropped log stays unshown");
        assert_eq!(zone.model.shown(), Shown::Main);

        assert_eq!(zone.model.step_subagent(Step::Next), ShowStep::Stay, "the first, whose log dropped");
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
        let mut nested = dropped(child(2, Some(1), "code-reviewer"));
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
            "--- child thread=2 parent=1 name=\"code-reviewer\" state=other:merged call=4 log=dropped\n",
            "--- task id=\"ping\" kind=shell state=paused thread=1 call=6\n",
            "--- goal status=active tokens=6149 seconds=17 objective=\"Ship it\"\n",
            // The menu, by `background-item:N`'s index: 0 is the label.
            "--- background trigger=\"1 waiting for approval\"\n",
            "--- background-item 1 \"Main conversation\" checked\n",
            "--- background-item 2 \"Explore\" description=\"waiting\" mark=\"Waiting for approval\"\n",
            "--- background-item 3 \"code-reviewer\" description=\"merged · from Explore\"\n",
            "--- background-item 6 \"ping\" description=\"paused · shell\"\n",
        ];
        for line in wanted {
            assert!(dump.contains(line), "{line:?} in {dump}");
        }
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
        let rows = [
            (ToolLine::Own, RowState::Closed, CallSheet),
            (ToolLine::Own, RowState::WithPermission, Nothing),
            (ToolLine::Own, RowState::Nothing, Nothing),
            (subagent.clone(), RowState::Closed, Conversation(ThreadId(4))),
            (subagent, RowState::Nothing, Conversation(ThreadId(4))),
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
}
