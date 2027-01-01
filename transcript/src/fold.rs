use std::fmt;

use crate::output::output_fields_len;
use crate::{
    AgentState, AgentTurn, Ask, BackgroundTask, Child, ChildState, Conversation, Entry, EntryId, Event, Goal, Kept, ListPage, MAX_CITATIONS,
    MAX_LIST_PAGES, MoreChoices, OptionControl, Pending, Plan, PlanBody, RemoteControl, RulesState, SentFiles, SessionOption, SlashCommand, Slot, StopReason, TEXT_CHUNK, ThreadId, ToolItem, Transcript, Trim, TurnState, Window,
};

/// An event [`Transcript::apply`] couldn't apply. The log is unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoldError {
    /// An `Added` whose id isn't the next one.
    OutOfOrder { id: EntryId, expected: EntryId },
    /// An event for an entry the log doesn't have (never added, or trimmed).
    UnknownEntry { id: EntryId },
    /// An `Appended` for an entry with no text to grow.
    NotAppendable { id: EntryId },
    /// A `Cited` for an entry that isn't an agent message.
    NotAnAgentMessage { id: EntryId },
    /// A `Cited` whose `at` is past the message's text, or not on a
    /// character boundary of it.
    CitationOutOfRange { id: EntryId, at: u64, len: u64 },
    /// A `Cited` past [`MAX_CITATIONS`] for one message.
    TooManyCitations { id: EntryId },
    /// A `ToolChanged`, `ToolItems` or `ToolOutput` for an entry that isn't
    /// a tool call.
    NotATool { id: EntryId },
    /// A `ToolItems` whose `from` is past the end of the content.
    ItemsOutOfRange { id: EntryId, from: u32, len: u32 },
    /// A `ToolOutput` for an item that is missing or isn't an output.
    NotAnOutput { id: EntryId, item: u32 },
    /// An `Answered` for an entry that isn't a permission request.
    NotAPermission { id: EntryId },
    /// An `Answered` for a permission request that already has an outcome.
    AlreadyAnswered { id: EntryId },
    /// A `Replied` for an entry that isn't a question.
    NotAQuestion { id: EntryId },
    /// A `Replied` for a question that already has an outcome.
    AlreadyReplied { id: EntryId },
    /// A `Trimmed` past the last entry of a log that has entries.
    TrimPastEnd { through: EntryId, next: EntryId },
    /// A `Trimmed` that doesn't go past the last one.
    TrimBehind { through: EntryId, trimmed: EntryId },
    /// A `Cleared` past the last entry of a log that has entries.
    ClearPastEnd { through: EntryId, next: EntryId },
    /// A `Cleared` before an entry already cleared or trimmed.
    ClearBehind { through: EntryId, gone: EntryId },
    /// A `Pointed` for an entry that isn't a user message.
    NotAUserMessage { id: EntryId },
    /// A `Rewound` from an entry no log has yet.
    RewindPastEnd { from: EntryId, next: EntryId },
    /// A `Rewound` from before the log's first entry: one already cleared
    /// or trimmed, or none ever was.
    RewindBehind { from: EntryId, start: EntryId },
    /// A `Rewound` on a paged copy whose window names fewer entries than
    /// lie between the log's start and it, from at or below the first entry
    /// it names: the cut would empty the window and leave the ids between
    /// the start and `from` named by nothing, so no replay could rebuild
    /// the copy.
    RewindUnnamed {
        from: EntryId,
        named: EntryId,
        start: EntryId,
    },
    /// A `Window` on a transcript that already holds entries.
    WindowAfterEntries,
    /// A `Window` that starts before the next entry's id.
    WindowBehind { from: EntryId, next: EntryId },
    /// A `Window` with no earlier entries: a page that holds every entry
    /// has no window.
    WindowEmpty { from: EntryId },
    /// A fetched page that doesn't end right before the held entries.
    PageGap { last: EntryId, from: EntryId },
    /// A fetched page holding an entry at or before the last one trimmed,
    /// which no log still has.
    PageTrimmed { first: EntryId, through: EntryId },
    /// A fetched page whose entries and `more` don't fit the window: `more`
    /// with no entries, no `more` while earlier entries would remain, or
    /// more entries than the window has.
    WindowMismatch {
        earlier: u64,
        fetched: u64,
        more: bool,
    },
    /// A fetched page with entries for a transcript that holds every entry.
    NoWindow,
    /// A `Revised` for an entry that isn't a failure.
    NotAFailure { id: EntryId },
    /// A `Revised` whose revision isn't above the entry's.
    StaleRevision { id: EntryId, revision: u64, held: u64 },
    /// A `Revised` naming another incident than the entry's: the incident
    /// is the failure's identity.
    OtherIncident { id: EntryId },
    /// A `Compacted` for an entry that isn't a compaction.
    NotACompaction { id: EntryId },
    /// A `PlanAppended` for a plan the transcript doesn't hold.
    UnknownPlan { id: String },
    /// A `PlanAppended` for a checklist plan, which has no text to grow.
    NotAMarkdownPlan { id: String },
    /// A page of a list (`commands` or `options`) whose count is 0 or past
    /// [`crate::MAX_LIST_PAGES`], or whose index isn't below its count.
    BadListPage { list: &'static str, index: u16, count: u16 },
    /// A page of a list that doesn't follow the page before it: no list is
    /// pending, or the pending one expects another page or count.
    ListPageOutOfOrder { list: &'static str, index: u16, count: u16 },
    /// A page of options whose `more` doesn't name the select the page
    /// before ended with, or comes on a list's first page.
    MoreUnmatched { option: String },
    /// An `Asked` whose request isn't an unanswered permission, or whose
    /// call isn't a tool call.
    NotAnAsk { thread: ThreadId, entry: EntryId },
    /// A `Cut` to another kind of entry, or to a request answered
    /// otherwise than the one held.
    NotACut { id: EntryId },
    /// A `SentLooked` for an entry that isn't a sent-files entry.
    NotSentFiles { id: EntryId },
    /// A `SentLooked` for an entry whose files were looked at already, or
    /// naming other files than the entry's.
    NotLooking { id: EntryId },
}

impl fmt::Display for FoldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfOrder { id, expected } => {
                write!(f, "entry {id} was added where entry {expected} was next")
            }
            Self::UnknownEntry { id } => write!(f, "there is no entry {id}"),
            Self::NotAppendable { id } => write!(f, "entry {id} has no text to append to"),
            Self::NotAnAgentMessage { id } => {
                write!(f, "entry {id} isn't an agent message, so it can't cite a link")
            }
            Self::CitationOutOfRange { id, at, len } => write!(
                f,
                "agent message {id} cites a link at byte {at}, outside its {len} bytes of text"
            ),
            Self::TooManyCitations { id } => write!(
                f,
                "agent message {id} cites more than {MAX_CITATIONS} links"
            ),
            Self::NotATool { id } => write!(f, "entry {id} isn't a tool call"),
            Self::ItemsOutOfRange { id, from, len } => write!(
                f,
                "tool call {id}'s content was replaced from item {from}, but it has {len}"
            ),
            Self::NotAnOutput { id, item } => {
                write!(f, "tool call {id} has no output item {item}")
            }
            Self::NotAPermission { id } => write!(f, "entry {id} isn't a permission request"),
            Self::AlreadyAnswered { id } => {
                write!(f, "permission request {id} was already answered")
            }
            Self::NotAQuestion { id } => write!(f, "entry {id} isn't a question"),
            Self::AlreadyReplied { id } => write!(f, "question {id} was already answered"),
            Self::TrimPastEnd { through, next } => {
                write!(
                    f,
                    "trimmed through entry {through}, but the next entry is {next}"
                )
            }
            Self::TrimBehind { through, trimmed } => write!(
                f,
                "trimmed through entry {through}, but entries through {trimmed} were already"
            ),
            Self::ClearPastEnd { through, next } => write!(
                f,
                "cleared through entry {through}, but the next entry is {next}"
            ),
            Self::ClearBehind { through, gone } => write!(
                f,
                "cleared through entry {through}, but entries through {gone} were already gone"
            ),
            Self::NotAUserMessage { id } => write!(f, "entry {id} isn't a user message"),
            Self::RewindPastEnd { from, next } => write!(
                f,
                "rewound from entry {from}, but the next entry is {next}"
            ),
            Self::RewindBehind { from, start } => write!(
                f,
                "rewound from entry {from}, but the log starts at entry {start}"
            ),
            Self::RewindUnnamed { from, named, start } => write!(
                f,
                "rewound from entry {from}, but the window names entries from {named} and the log starts at entry {start}"
            ),
            Self::WindowAfterEntries => {
                f.write_str("a page's window came after entries were already held")
            }
            Self::WindowBehind { from, next } => write!(
                f,
                "a page's window starts at entry {from}, but the next entry is {next}"
            ),
            Self::WindowEmpty { from } => {
                write!(f, "a page's window at entry {from} has no earlier entries")
            }
            Self::PageGap { last, from } => write!(
                f,
                "a fetched page ends at entry {last}, but the held entries start at {from}"
            ),
            Self::PageTrimmed { first, through } => write!(
                f,
                "a fetched page starts at entry {first}, but the entries through {through} were trimmed"
            ),
            Self::WindowMismatch {
                earlier,
                fetched,
                more,
            } => {
                let more = if *more {
                    "more to fetch"
                } else {
                    "nothing more to fetch"
                };
                write!(
                    f,
                    "a fetched page of {fetched} entries with {more} doesn't fit the {earlier} earlier entries"
                )
            }
            Self::NoWindow => {
                f.write_str("a fetched page came for a transcript that holds every entry")
            }
            Self::NotAFailure { id } => write!(f, "entry {id} isn't a failure, so it can't be revised"),
            Self::StaleRevision { id, revision, held } => write!(
                f,
                "failure {id} was revised to revision {revision}, but it holds revision {held}"
            ),
            Self::NotACompaction { id } => write!(f, "entry {id} isn't a compaction"),
            Self::OtherIncident { id } => write!(f, "failure {id} was revised with another incident's record"),
            Self::UnknownPlan { id } => write!(f, "text was appended to plan {id:?}, which isn't held"),
            Self::NotAMarkdownPlan { id } => {
                write!(f, "text was appended to plan {id:?}, which is a checklist")
            }
            Self::BadListPage { list, index, count } => {
                write!(f, "a page of {list} is page {index} of {count}, which no list has")
            }
            Self::ListPageOutOfOrder { list, index, count } => write!(
                f,
                "page {index} of {count} of {list} doesn't follow the page before it"
            ),
            Self::MoreUnmatched { option } => write!(
                f,
                "a page of options continues option {option:?}, which the page before didn't end with"
            ),
            Self::NotAnAsk { thread, entry } => {
                write!(f, "subagent {thread}'s entry {entry} isn't a permission request that waits")
            }
            Self::NotACut { id } => write!(f, "entry {id} was cut to an entry that isn't a cut of it"),
            Self::NotSentFiles { id } => write!(f, "entry {id} isn't files the agent sent"),
            Self::NotLooking { id } => {
                write!(f, "the sent files of entry {id} were looked at already, or are others")
            }
        }
    }
}

impl std::error::Error for FoldError {}

/// What a fold changed beside the log ([`Transcript::apply_noting`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Folded {
    /// A held list of commands or options was replaced: a whole list, or
    /// a paged list's last page.
    pub lists: bool,
}

/// Where a checked page of a list goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Paged {
    /// A list's first page (or its only one): a new list, dropping one
    /// still pending.
    Starts,
    /// The page after the pending list's last.
    Follows,
}

/// Checks `page` of the list named `list` against the pending one
/// (decision 5): a count of 1 to [`MAX_LIST_PAGES`] and an index below it;
/// page 0 starts a list, and page `k` follows page `k − 1` of the same
/// count.
fn check_page<T>(list: &'static str, pending: Option<&Pending<T>>, page: ListPage) -> Result<Paged, FoldError> {
    let ListPage { index, count } = page;
    if count == 0 || usize::from(count) > MAX_LIST_PAGES || index >= count {
        return Err(FoldError::BadListPage { list, index, count });
    }
    if index == 0 {
        return Ok(Paged::Starts);
    }
    match pending {
        Some(pending) if pending.next == index && pending.count == count => Ok(Paged::Follows),
        Some(_) | None => Err(FoldError::ListPageOutOfOrder { list, index, count }),
    }
}

/// The pending list a checked page goes into: the one it follows, else a
/// new one of the page's count; its next page is the one after this.
fn started<T>(list: Paged, pending: Option<Pending<T>>, page: ListPage) -> Pending<T> {
    let mut pending = match (list, pending) {
        (Paged::Follows, Some(pending)) => pending,
        (Paged::Starts, _) | (Paged::Follows, None) => Pending {
            next: 0,
            count: page.count,
            list: Vec::new(),
        },
    };
    pending.next = page.index.saturating_add(1);
    pending
}

/// What the session list says an agent session is doing, in program
/// status's names (design decision 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    Idle,
    Working,
    Blocked,
    Done,
    Error,
}

impl Transcript {
    /// A new session's log: no entries, the slot empty, no turn, the agent
    /// starting.
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies one event, or says why it can't and leaves the log as it was.
    pub fn apply(&mut self, event: &Event) -> Result<(), FoldError> {
        self.apply_noting(event).map(|_| ())
    }

    /// [`Transcript::apply`], saying what changed that a reader redraws
    /// apart from the log: whether a held list was replaced (OpenSpec
    /// change `agents-bounds-no-silent-loss`, decision 5), which a page
    /// before a list's last doesn't do.
    pub fn apply_noting(&mut self, event: &Event) -> Result<Folded, FoldError> {
        if let Some(id) = entry_change(event)
            && self.window.is_some_and(|window| id < window.from)
        {
            // Not held: a later fetch brings the entry as it is then.
            return Ok(Folded::default());
        }
        match event {
            Event::Commands { commands, page } => {
                let list = check_page("commands", self.pending_commands.as_ref(), *page)?;
                return Ok(self.take_commands(commands, *page, list));
            }
            Event::Options { more, options, page } => {
                let list = check_page("options", self.pending_options.as_ref(), *page)?;
                if let Some(more) = more {
                    let ends_with_it = match (&list, &self.pending_options) {
                        (Paged::Follows, Some(pending)) => pending.list.last().is_some_and(|option| {
                            option.id == more.option && matches!(option.kind, OptionControl::Select { .. })
                        }),
                        (Paged::Follows, None) | (Paged::Starts, _) => false,
                    };
                    if !ends_with_it {
                        return Err(FoldError::MoreUnmatched {
                            option: more.option.clone(),
                        });
                    }
                }
                return Ok(self.take_options(more.as_ref(), options, *page, list));
            }
            Event::Added { .. }
            | Event::Appended { .. }
            | Event::Cited { .. }
            | Event::ToolChanged { .. }
            | Event::ToolItems { .. }
            | Event::ToolOutput { .. }
            | Event::Answered { .. }
            | Event::Replied { .. }
            | Event::Queue { .. }
            | Event::Turn { .. }
            | Event::AgentTurn { .. }
            | Event::Agent { .. }
            | Event::Conversation { .. }
            | Event::Trimmed { .. }
            | Event::Cleared { .. }
            | Event::Pointed { .. }
            | Event::Rewound { .. }
            | Event::Window { .. }
            | Event::Plan { .. }
            | Event::PlanAppended { .. }
            | Event::PlanRemoved { .. }
            | Event::Revised { .. }
            | Event::Compacted { .. }
            | Event::Suggested { .. }
            | Event::Child { .. }
            | Event::Asked(_)
            | Event::AskSettled { .. }
            | Event::Cut { .. }
            | Event::SentLooked { .. }
            | Event::Task { .. }
            | Event::TaskRemoved { .. }
            | Event::Goal { .. }
            | Event::RemoteControl { .. }
            | Event::Rules { .. } => {}
        }
        self.apply_other(event)?;
        Ok(Folded::default())
    }

    /// A checked page of commands folded: the list started, grown, or,
    /// at its last page, held.
    fn take_commands(&mut self, commands: &[SlashCommand], page: ListPage, list: Paged) -> Folded {
        let mut pending = started(list, self.pending_commands.take(), page);
        pending.list.extend(commands.iter().cloned());
        if page.is_last() {
            self.commands = pending.list;
            return Folded { lists: true };
        }
        self.pending_commands = Some(pending);
        Folded::default()
    }

    /// A checked page of options folded, as [`Self::take_commands`],
    /// `more`'s choices added to the select the list ends with.
    fn take_options(
        &mut self,
        more: Option<&MoreChoices>,
        options: &[SessionOption],
        page: ListPage,
        list: Paged,
    ) -> Folded {
        let mut pending = started(list, self.pending_options.take(), page);
        if let Some(more) = more
            && let Some(SessionOption {
                kind: OptionControl::Select { choices, .. },
                ..
            }) = pending.list.last_mut()
        {
            choices.extend(more.choices.iter().cloned());
        }
        pending.list.extend(options.iter().cloned());
        if page.is_last() {
            self.options = pending.list;
            return Folded { lists: true };
        }
        self.pending_options = Some(pending);
        Folded::default()
    }

    /// Applies an event that isn't a list's page.
    fn apply_other(&mut self, event: &Event) -> Result<(), FoldError> {
        match event {
            Event::Added { id, entry } => {
                if *id != self.next {
                    return Err(FoldError::OutOfOrder {
                        id: *id,
                        expected: self.next,
                    });
                }
                let mut entry = entry.clone();
                entry.bound_tool();
                let size = entry.measure();
                self.entries.push_back(Kept {
                    id: *id,
                    entry,
                    size,
                });
                self.size += size;
                self.next = id.next();
            }
            Event::Appended { id, text } => {
                let kept = self.kept_mut(*id)?;
                let Some(own) = kept.entry.text_mut() else {
                    return Err(FoldError::NotAppendable { id: *id });
                };
                own.push_str(text);
                let grown = escaped_len(text);
                kept.size += grown;
                self.size += grown;
            }
            Event::Cited { id, citation } => {
                let kept = self.kept_mut(*id)?;
                let Entry::Agent { text, citations, .. } = &mut kept.entry else {
                    return Err(FoldError::NotAnAgentMessage { id: *id });
                };
                let len = text.len() as u64;
                let on_boundary = usize::try_from(citation.at).is_ok_and(|at| text.is_char_boundary(at));
                if citation.at > len || !on_boundary {
                    return Err(FoldError::CitationOutOfRange {
                        id: *id,
                        at: citation.at,
                        len,
                    });
                }
                if citations.len() >= MAX_CITATIONS {
                    return Err(FoldError::TooManyCitations { id: *id });
                }
                citations.push(citation.clone());
                let (was, size) = (kept.size, kept.entry.measure());
                kept.size = size;
                self.size = self.size - was + size;
            }
            Event::ToolChanged {
                id,
                title,
                kind,
                status,
                locations,
                input,
                result,
                more,
                hint,
                backgrounded,
            } => {
                let kept = self.kept_mut(*id)?;
                let Entry::Tool {
                    title: own_title,
                    kind: own_kind,
                    status: own_status,
                    locations: own_locations,
                    input: own_input,
                    result: own_result,
                    more: own_more,
                    hint: own_hint,
                    backgrounded: own_backgrounded,
                    ..
                } = &mut kept.entry
                else {
                    return Err(FoldError::NotATool { id: *id });
                };
                if let Some(title) = title {
                    own_title.clone_from(title);
                }
                if let Some(kind) = kind {
                    *own_kind = *kind;
                }
                if let Some(status) = status {
                    *own_status = *status;
                }
                if let Some(locations) = locations {
                    own_locations.clone_from(locations);
                }
                if let Some(input) = input {
                    own_input.clone_from(input);
                }
                if let Some(result) = result {
                    own_result.clone_from(result);
                }
                if let Some(more) = more {
                    *own_more = *more;
                }
                if let Some(hint) = hint {
                    *own_hint = Some(hint.clone());
                }
                *own_backgrounded |= *backgrounded;
                kept.entry.bound_tool();
                self.resize_entry(*id);
            }
            Event::ToolItems { id, from, items } => {
                let kept = self.kept_mut(*id)?;
                let Entry::Tool { content, .. } = &mut kept.entry else {
                    return Err(FoldError::NotATool { id: *id });
                };
                let len = u32::try_from(content.len()).unwrap_or(u32::MAX);
                if *from > len {
                    return Err(FoldError::ItemsOutOfRange {
                        id: *id,
                        from: *from,
                        len,
                    });
                }
                content.truncate(*from as usize);
                content.extend(items.iter().cloned());
                kept.entry.bound_tool();
                self.resize_entry(*id);
            }
            Event::ToolOutput {
                id,
                item,
                text,
                exit,
            } => {
                let kept = self.kept_mut(*id)?;
                let Entry::Tool { content, .. } = &mut kept.entry else {
                    return Err(FoldError::NotATool { id: *id });
                };
                let Some(ToolItem::Output(output)) = content.get_mut(*item as usize) else {
                    return Err(FoldError::NotAnOutput { id: *id, item: *item });
                };
                let before = output_fields_len(output);
                let dropped = output.append(text);
                if let Some(exit) = exit {
                    let mut exit = exit.clone();
                    exit.bound();
                    output.exit = Some(exit);
                }
                let after = output_fields_len(output);
                // Grown by the text and shrunk by what was dropped, with no
                // re-encode per piece; `omitted`, `partial` and `exit` are
                // measured alone.
                let old = kept.size;
                let size = (old + escaped_len(text) + after).saturating_sub(dropped + before);
                kept.size = size;
                self.size = self.size.saturating_sub(old) + size;
            }
            Event::Answered { id, outcome } => {
                let kept = self.kept_mut(*id)?;
                let Entry::Permission {
                    outcome: own_outcome,
                    ..
                } = &mut kept.entry
                else {
                    return Err(FoldError::NotAPermission { id: *id });
                };
                if own_outcome.is_some() {
                    return Err(FoldError::AlreadyAnswered { id: *id });
                }
                *own_outcome = Some(outcome.clone());
                self.resize_entry(*id);
            }
            Event::Replied { id, outcome } => {
                let kept = self.kept_mut(*id)?;
                let Entry::Question {
                    outcome: own_outcome,
                    ..
                } = &mut kept.entry
                else {
                    return Err(FoldError::NotAQuestion { id: *id });
                };
                if own_outcome.is_some() {
                    return Err(FoldError::AlreadyReplied { id: *id });
                }
                *own_outcome = Some(outcome.clone());
                self.resize_entry(*id);
            }
            Event::Queue { slot } => self.slot = slot.clone(),
            Event::Turn { state } => self.turn = state.clone(),
            Event::AgentTurn { state } => self.agent_turn = *state,
            Event::Agent { state } => self.agent = state.clone(),
            Event::Conversation { conversation } => {
                self.conversation = Some(conversation.clone());
            }
            Event::Trimmed { through, dropped } => self.trim(*through, *dropped)?,
            Event::Cleared { through, .. } => self.clear(*through)?,
            Event::Pointed { id, point } => {
                let kept = self.kept_mut(*id)?;
                let Entry::User { point: own, .. } = &mut kept.entry else {
                    return Err(FoldError::NotAUserMessage { id: *id });
                };
                own.clone_from(point);
                self.resize_entry(*id);
            }
            Event::Rewound { from } => self.rewind(*from)?,
            // Folded by `apply_noting` before this.
            Event::Commands { .. } | Event::Options { .. } => {}
            Event::Plan { plan } => match self.plans.iter_mut().find(|held| held.id == plan.id) {
                Some(held) => held.clone_from(plan),
                None => self.plans.push(plan.clone()),
            },
            Event::PlanAppended { id, text, cut } => {
                let Some(held) = self.plans.iter_mut().find(|held| held.id == *id) else {
                    return Err(FoldError::UnknownPlan { id: id.clone() });
                };
                let PlanBody::Markdown {
                    text: own,
                    cut: own_cut,
                    ..
                } = &mut held.body
                else {
                    return Err(FoldError::NotAMarkdownPlan { id: id.clone() });
                };
                own.push_str(text);
                *own_cut |= *cut;
            }
            Event::PlanRemoved { id } => self.plans.retain(|held| held.id != *id),
            Event::Revised { id, failure } => {
                let kept = self.kept_mut(*id)?;
                let Entry::Failure(own) = &mut kept.entry else {
                    return Err(FoldError::NotAFailure { id: *id });
                };
                if failure.incident != own.incident {
                    return Err(FoldError::OtherIncident { id: *id });
                }
                if failure.revision <= own.revision {
                    return Err(FoldError::StaleRevision {
                        id: *id,
                        revision: failure.revision,
                        held: own.revision,
                    });
                }
                own.clone_from(failure);
                self.resize_entry(*id);
            }
            Event::Compacted {
                id,
                status,
                facts,
                error,
                clear_summary,
            } => {
                let kept = self.kept_mut(*id)?;
                let Entry::Compaction {
                    status: own_status,
                    facts: own_facts,
                    error: own_error,
                    summary,
                    ..
                } = &mut kept.entry
                else {
                    return Err(FoldError::NotACompaction { id: *id });
                };
                own_status.clone_from(status);
                own_facts.clone_from(facts);
                own_error.clone_from(error);
                if *clear_summary {
                    summary.clear();
                }
                self.resize_entry(*id);
            }
            Event::Suggested { text } => self.suggestion.clone_from(text),
            Event::Child { child } => match self.children.iter_mut().find(|held| held.thread == child.thread) {
                Some(held) => held.clone_from(child),
                None => self.children.push(child.clone()),
            },
            Event::Asked(ask) => {
                if !ask.is_pending() {
                    return Err(FoldError::NotAnAsk {
                        thread: ask.thread,
                        entry: ask.entry,
                    });
                }
                let mut ask = (**ask).clone();
                if let Some(call) = &mut ask.call {
                    call.bound_tool();
                }
                let same = |held: &&mut Ask| (held.thread, held.entry) == (ask.thread, ask.entry);
                match self.asks.iter_mut().find(same) {
                    Some(held) => *held = ask,
                    None => self.asks.push(ask),
                }
            }
            Event::AskSettled { thread, entry } => {
                self.asks.retain(|held| (held.thread, held.entry) != (*thread, *entry));
            }
            Event::Cut { id, entry } => {
                let kept = self.kept_mut(*id)?;
                if !entry.is_cut_of(&kept.entry) {
                    return Err(FoldError::NotACut { id: *id });
                }
                kept.entry.clone_from(entry);
                kept.entry.bound_tool();
                self.resize_entry(*id);
            }
            Event::SentLooked { id, files: looked } => {
                let kept = self.kept_mut(*id)?;
                let Entry::Sent { files, .. } = &mut kept.entry else {
                    return Err(FoldError::NotSentFiles { id: *id });
                };
                if !files.completed_by(looked) {
                    return Err(FoldError::NotLooking { id: *id });
                }
                *files = SentFiles::Looked { files: looked.clone() };
                self.resize_entry(*id);
            }
            Event::Task { task } => match self.tasks.iter_mut().find(|held| held.id == task.id) {
                Some(held) => held.clone_from(task),
                None => self.tasks.push(task.clone()),
            },
            Event::TaskRemoved { id } => self.tasks.retain(|held| held.id != *id),
            Event::Goal { goal } => self.goal.clone_from(goal),
            Event::RemoteControl { state } => self.remote.clone_from(state),
            Event::Rules { state } => self.rules.clone_from(state),
            Event::Window { from, earlier } => {
                if !self.entries.is_empty() {
                    return Err(FoldError::WindowAfterEntries);
                }
                if *from < self.next {
                    return Err(FoldError::WindowBehind {
                        from: *from,
                        next: self.next,
                    });
                }
                if *earlier == 0 {
                    return Err(FoldError::WindowEmpty { from: *from });
                }
                self.next = *from;
                self.window = Some(Window {
                    from: *from,
                    earlier: *earlier,
                });
            }
        }
        Ok(())
    }

    fn trim(&mut self, through: EntryId, dropped: u64) -> Result<(), FoldError> {
        self.trim_entries(through, dropped)?;
        if let Some(window) = self.window {
            // Below the window, the trim takes entries the server kept and
            // this copy never held: fewer remain to fetch. At or past it,
            // the held entries were dropped through it, so nothing earlier
            // is left.
            let earlier = if through < window.from {
                window
                    .earlier
                    .min(window.from.0.saturating_sub(through.0).saturating_sub(1))
            } else {
                0
            };
            self.window = (earlier > 0).then_some(Window {
                from: window.from,
                earlier,
            });
        }
        Ok(())
    }

    /// The last entry no log still has: the last cleared or trimmed one.
    pub(crate) fn gone_through(&self) -> Option<EntryId> {
        let trimmed = self.trimmed.map(|trim| trim.through);
        match (trimmed, self.cleared) {
            (Some(trimmed), Some(cleared)) => Some(trimmed.max(cleared)),
            (Some(gone), None) | (None, Some(gone)) => Some(gone),
            (None, None) => None,
        }
    }

    /// [`Event::Cleared`]: every entry through `through` goes, with what
    /// belonged to the cleared conversation; a window goes with them.
    fn clear(&mut self, through: EntryId) -> Result<(), FoldError> {
        if let Some(gone) = self.gone_through()
            && through < gone
        {
            return Err(FoldError::ClearBehind { through, gone });
        }
        if through >= self.next && !self.entries.is_empty() {
            return Err(FoldError::ClearPastEnd {
                through,
                next: self.next,
            });
        }
        while let Some(front) = self.entries.front()
            && front.id <= through
        {
            self.size = self.size.saturating_sub(front.size);
            self.entries.pop_front();
        }
        if through >= self.next {
            self.next = through.next();
        }
        self.window = self.window.and_then(|window| {
            let earlier = if through < window.from {
                window
                    .earlier
                    .min(window.from.0.saturating_sub(through.0).saturating_sub(1))
            } else {
                0
            };
            (earlier > 0).then_some(Window {
                from: window.from,
                earlier,
            })
        });
        self.trimmed = None;
        self.cleared = Some(through);
        self.plans.clear();
        self.children.clear();
        self.asks.clear();
        self.tasks.clear();
        self.goal = None;
        self.remote = None;
        self.slot = Slot::Empty;
        self.suggestion = None;
        self.turn = TurnState::Idle;
        self.agent_turn = AgentTurn::Idle;
        Ok(())
    }

    /// [`Event::Rewound`]: `from` and every later entry go, and the next
    /// entry takes `from`'s id. On a paged copy, entries the server kept
    /// before the window and from `from` on go from what is left to fetch.
    fn rewind(&mut self, from: EntryId) -> Result<(), FoldError> {
        let start = self.gone_through().map_or(EntryId::FIRST, EntryId::next);
        if from < start {
            return Err(FoldError::RewindBehind { from, start });
        }
        if from >= self.next {
            return Err(FoldError::RewindPastEnd {
                from,
                next: self.next,
            });
        }
        // A cut that takes every entry the window names drops it, and the
        // copy numbers on from `from`, which only the log's start (a trim
        // or a clear) rebuilds in a replay: a window that names fewer
        // entries than lie after the start can't be emptied, as a fetch
        // that leaves nothing earlier must start the log (`prepend`).
        if let Some(window) = self.window
            && from < window.from
        {
            let named = EntryId(window.from.0.saturating_sub(window.earlier));
            if named > start && from <= named {
                return Err(FoldError::RewindUnnamed { from, named, start });
            }
        }
        while let Some(back) = self.entries.back()
            && back.id >= from
        {
            self.size = self.size.saturating_sub(back.size);
            self.entries.pop_back();
        }
        self.next = from;
        self.window = self.window.and_then(|window| {
            if from >= window.from {
                return Some(window);
            }
            // The kept entries before the window run up to it, so those
            // from `from` on are the window's last `window.from - from`.
            let earlier = window.earlier.saturating_sub(window.from.0 - from.0);
            (earlier > 0).then_some(Window { from, earlier })
        });
        self.suggestion = None;
        Ok(())
    }

    /// The last entry of the conversation last cleared, if one was
    /// (OpenSpec change `agents-clear-rename`).
    pub fn cleared_through(&self) -> Option<EntryId> {
        self.cleared
    }

    fn trim_entries(&mut self, through: EntryId, dropped: u64) -> Result<(), FoldError> {
        if let Some(gone) = self.gone_through()
            && through <= gone
        {
            return Err(FoldError::TrimBehind {
                through,
                trimmed: gone,
            });
        }
        if through >= self.next && !self.entries.is_empty() {
            return Err(FoldError::TrimPastEnd {
                through,
                next: self.next,
            });
        }
        while let Some(front) = self.entries.front()
            && front.id <= through
        {
            self.size = self.size.saturating_sub(front.size);
            self.entries.pop_front();
        }
        if through >= self.next {
            self.next = through.next();
        }
        let before = self.trimmed.map_or(0, |trim| trim.dropped);
        self.trimmed = Some(Trim {
            through,
            dropped: before.saturating_add(dropped),
        });
        Ok(())
    }

    fn index(&self, id: EntryId) -> Result<usize, FoldError> {
        self.entries
            .binary_search_by_key(&id, |kept| kept.id)
            .map_err(|_| FoldError::UnknownEntry { id })
    }

    fn kept_mut(&mut self, id: EntryId) -> Result<&mut Kept, FoldError> {
        let index = self.index(id)?;
        self.entries
            .get_mut(index)
            .ok_or(FoldError::UnknownEntry { id })
    }

    /// Measures an entry again after a change that isn't an append.
    fn resize_entry(&mut self, id: EntryId) {
        if let Ok(index) = self.index(id)
            && let Some(kept) = self.entries.get_mut(index)
        {
            let size = kept.entry.measure();
            self.size = self.size.saturating_sub(kept.size) + size;
            kept.size = size;
        }
    }

    /// The queue slot.
    pub fn slot(&self) -> &Slot {
        &self.slot
    }

    pub fn turn(&self) -> &TurnState {
        &self.turn
    }

    /// The agent's own turn (`agents-form-elicitation`, decision 14).
    pub fn agent_turn(&self) -> AgentTurn {
        self.agent_turn
    }

    pub fn agent(&self) -> &AgentState {
        &self.agent
    }

    /// The agent's conversation, once it gave one; it stays after the
    /// agent ends.
    pub fn conversation(&self) -> Option<&Conversation> {
        self.conversation.as_ref()
    }

    /// The agent's slash commands, as it last listed them; empty while the
    /// agent offers none or isn't running.
    pub fn commands(&self) -> &[SlashCommand] {
        &self.commands
    }

    /// This transcript with no list pending, as a replay rebuilds it.
    #[cfg(test)]
    pub(crate) fn without_pending_lists(&self) -> Self {
        Self {
            pending_commands: None,
            pending_options: None,
            ..self.clone()
        }
    }

    /// Whether a list's pages are arriving and its last hasn't yet
    /// (OpenSpec change `agents-bounds-no-silent-loss`, decision 5); never
    /// on the server's log after a step.
    pub fn has_pending_list(&self) -> bool {
        self.pending_commands.is_some() || self.pending_options.is_some()
    }

    /// The session's options, as the agent last listed them; empty while
    /// the agent offers none or isn't running.
    pub fn options(&self) -> &[SessionOption] {
        &self.options
    }

    /// The agent's plans, in the order each was first set (OpenSpec change
    /// `agents-plans`). They stay when the agent stops: they are the
    /// conversation's.
    pub fn plans(&self) -> &[Plan] {
        &self.plans
    }

    /// The agent's predicted next prompt, while it has one (OpenSpec change
    /// `agents-air-extensions`, decision 8).
    pub fn suggestion(&self) -> Option<&str> {
        self.suggestion.as_deref()
    }

    /// The session's subagents, in the order each was first set (OpenSpec
    /// change `agents-air-background-work`, decision 4). They stay when the
    /// agent stops, ended; a clear cuts them.
    pub fn children(&self) -> &[Child] {
        &self.children
    }

    /// The subagent with this thread, if the session holds one.
    pub fn child(&self, thread: ThreadId) -> Option<&Child> {
        self.children.iter().find(|child| child.thread == thread)
    }

    /// The subagents' permission requests that wait on a person, oldest
    /// first, on a client's copy (OpenSpec change
    /// `agents-breadcrumb-menus`, decision 4): what the main conversation
    /// shows after its last entry.
    pub fn asks(&self) -> &[Ask] {
        &self.asks
    }

    /// The agent's background tasks, in the order each was first set
    /// (decision 7).
    pub fn tasks(&self) -> &[BackgroundTask] {
        &self.tasks
    }

    /// The background task with id `id`, if the session holds one.
    pub fn task(&self, id: &str) -> Option<&BackgroundTask> {
        self.tasks.iter().find(|task| task.id == id)
    }

    /// The agent's goal, while it has one (decision 12).
    pub fn goal(&self) -> Option<&Goal> {
        self.goal.as_ref()
    }

    /// Whether Remote Control is on, as the agent last said; `None` when
    /// nothing is known (OpenSpec change `agents-remote-control`).
    pub fn remote_control(&self) -> Option<&RemoteControl> {
        self.remote.as_ref()
    }

    /// What a client shows of the session's permission rules; `None` when it
    /// has none (OpenSpec change `agents-permission-rules`).
    pub fn rules(&self) -> Option<&RulesState> {
        self.rules.as_ref()
    }

    /// The plan with id `id`, if the session holds one.
    pub fn plan(&self, id: &str) -> Option<&Plan> {
        self.plans.iter().find(|plan| plan.id == id)
    }

    /// The kept entries, oldest first.
    pub fn entries(&self) -> impl DoubleEndedIterator<Item = (EntryId, &Entry)> {
        self.entries.iter().map(|kept| (kept.id, &kept.entry))
    }

    /// The kept entries from `id` on, oldest first: from `id` when it is
    /// held, else from the first held one after it (OpenSpec change
    /// `agents-absorb-cost`: what a change added, found by search rather
    /// than a walk from the start).
    pub fn entries_from(&self, id: EntryId) -> impl Iterator<Item = (EntryId, &Entry)> {
        let start = self.entries.partition_point(|kept| kept.id < id);
        self.entries
            .range(start..)
            .map(|kept| (kept.id, &kept.entry))
    }

    pub fn entry(&self, id: EntryId) -> Option<&Entry> {
        let index = self.index(id).ok()?;
        self.entries.get(index).map(|kept| &kept.entry)
    }

    /// The id the next entry gets.
    pub fn next_id(&self) -> EntryId {
        self.next
    }

    /// How many entries were trimmed in all.
    pub fn dropped(&self) -> u64 {
        self.trimmed.map_or(0, |trim| trim.dropped)
    }

    /// The kept entries' encoded length, each with its [`ENTRY_FRAMING`]:
    /// what the log's bound, a trim and a page's budget count.
    pub fn encoded_len(&self) -> usize {
        self.size
    }

    /// What the session list shows for this log (design decision 15). The
    /// slot doesn't change it. While the agent is ready, a subagent blocked
    /// on a person blocks the session whatever the main turn does (OpenSpec
    /// change `agents-breadcrumb-menus`, decision 4).
    pub fn activity(&self) -> Activity {
        match &self.agent {
            AgentState::Starting { .. } | AgentState::LoggingIn { .. } => Activity::Working,
            // Nothing runs on the user's behalf while a conversation is
            // chosen (`agents-session-list`'s "A choosing zone waits
            // quietly").
            AgentState::Choosing { .. } => Activity::Idle,
            AgentState::LoginRequired { .. }
            | AgentState::Failed { .. }
            | AgentState::Exited { .. }
            | AgentState::Lost { .. } => Activity::Error,
            AgentState::Ready { .. } if self.children.iter().any(|child| child.state == ChildState::Blocked) => {
                Activity::Blocked
            }
            AgentState::Ready { .. } => match &self.turn {
                TurnState::Working | TurnState::Cancelling => Activity::Working,
                TurnState::Blocked => Activity::Blocked,
                TurnState::Idle => Activity::Idle,
                TurnState::Ended { stop } => match stop {
                    StopReason::EndTurn => Activity::Done,
                    StopReason::Cancelled => Activity::Idle,
                    StopReason::MaxTokens
                    | StopReason::MaxTurnRequests
                    | StopReason::Refusal
                    | StopReason::Other { .. } => Activity::Error,
                },
                TurnState::Failed { .. } => Activity::Error,
            },
        }
    }

    /// Drops the oldest entries whole until the kept ones' encoded length is
    /// at most `limit`, always keeping the newest, and returns the `Trimmed`
    /// it applied for them; `None` when nothing was dropped.
    pub fn trim_to(&mut self, limit: usize) -> Option<Event> {
        let mut size = self.size;
        let mut count: u64 = 0;
        let mut through = None;
        for kept in self
            .entries
            .iter()
            .take(self.entries.len().saturating_sub(1))
        {
            if size <= limit {
                break;
            }
            size = size.saturating_sub(kept.size);
            count += 1;
            through = Some(kept.id);
        }
        let event = Event::Trimmed {
            through: through?,
            dropped: count,
        };
        self.apply(&event).ok().map(|()| event)
    }
}

/// The entry a change to an existing entry names: the events a paged copy
/// ignores below its window.
pub(crate) fn entry_change(event: &Event) -> Option<EntryId> {
    match event {
        Event::Appended { id, .. }
        | Event::Cited { id, .. }
        | Event::ToolChanged { id, .. }
        | Event::ToolItems { id, .. }
        | Event::ToolOutput { id, .. }
        | Event::Answered { id, .. }
        | Event::Replied { id, .. }
        | Event::Revised { id, .. }
        | Event::Compacted { id, .. }
        | Event::Cut { id, .. }
        | Event::SentLooked { id, .. }
        | Event::Pointed { id, .. } => Some(*id),
        Event::Added { .. }
        | Event::Queue { .. }
        | Event::Turn { .. }
        | Event::AgentTurn { .. }
        | Event::Agent { .. }
        | Event::Conversation { .. }
        | Event::Trimmed { .. }
        | Event::Cleared { .. }
        | Event::Rewound { .. }
        | Event::Commands { .. }
        | Event::Options { .. }
        | Event::Plan { .. }
        | Event::PlanAppended { .. }
        | Event::PlanRemoved { .. }
        | Event::Suggested { .. }
        | Event::Child { .. }
        | Event::Asked(_)
        | Event::AskSettled { .. }
        | Event::Task { .. }
        | Event::TaskRemoved { .. }
        | Event::Goal { .. }
        | Event::RemoteControl { .. }
        | Event::Rules { .. }
        | Event::Window { .. } => None,
    }
}

/// `text` in pieces of at most [`TEXT_CHUNK`] bytes, cut at character
/// boundaries; one empty piece for empty text.
pub fn chunks(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let left = rest?;
        if left.len() <= TEXT_CHUNK {
            rest = None;
            return Some(left);
        }
        let mut cut = TEXT_CHUNK;
        while !left.is_char_boundary(cut) {
            cut -= 1;
        }
        let (piece, after) = left.split_at(cut);
        rest = Some(after);
        Some(piece)
    })
}

/// How many bytes `text` takes inside a JSON string, as serde_json escapes
/// it: `"` and `\` take two, the control characters two (`\b`, `\t`, `\n`,
/// `\f`, `\r`) or six (`\u00XX`). Cleaned text ([`clean`]) takes at most
/// twice its bytes.
pub fn escaped_len(text: &str) -> usize {
    text.bytes()
        .map(|byte| match byte {
            b'"' | b'\\' | 0x08 | b'\t' | b'\n' | 0x0c | b'\r' => 2,
            0x00..=0x1f => 6,
            _ => 1,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fuzz::XorShift;
    use crate::harness::*;
    use crate::*;

    #[test]
    fn chunks_append_to_one_entry() {
        let transcript = fold(&[
            added(1, agent("Hel")),
            Event::Appended {
                id: EntryId(1),
                text: "lo".into(),
            },
            Event::Appended {
                id: EntryId(1),
                text: "!".into(),
            },
        ])
        .unwrap();
        let entries: Vec<_> = transcript.entries().collect();
        assert_eq!(entries, [(EntryId(1), &agent("Hello!"))]);
        assert_eq!(transcript.next_id(), EntryId(2));
    }

    /// A relayed entry is a text entry: appends grow it.
    #[test]
    fn a_relayed_entry_grows_by_appends() {
        let transcript = fold(&[
            added(1, Entry::Relayed { text: "[Request".into() }),
            Event::Appended {
                id: EntryId(1),
                text: " interrupted]".into(),
            },
        ])
        .unwrap();
        let entries: Vec<_> = transcript.entries().collect();
        assert_eq!(entries, [(EntryId(1), &Entry::Relayed { text: "[Request interrupted]".into() })]);
    }

    /// `agents-subagent-spawn-line` decision 2: a subagent's start and a
    /// message to one are entries like any, which nothing grows.
    #[test]
    fn a_subagents_start_and_a_message_to_it_are_entries_that_never_change() {
        let start = Entry::Subagent { thread: ThreadId(1) };
        let messaged = Entry::SubagentMessage {
            thread: ThreadId(1),
            task: Some("Now count them".into()),
        };
        let mut transcript = fold(&[added(1, start.clone()), added(2, tool("c1")), added(3, messaged.clone())]).unwrap();
        assert_eq!(transcript.entry(EntryId(1)), Some(&start));
        assert_eq!(transcript.encoded_len(), measured(&transcript));
        for id in [1, 3] {
            let grown = Event::Appended { id: EntryId(id), text: "x".into() };
            assert_eq!(transcript.apply(&grown), Err(FoldError::NotAppendable { id: EntryId(id) }));
        }
        transcript.apply(&Event::Trimmed { through: EntryId(2), dropped: 2 }).unwrap();
        assert_eq!(transcript.entries().collect::<Vec<_>>(), [(EntryId(3), &messaged)]);
        assert_eq!(transcript.encoded_len(), measured(&transcript));
        transcript.apply(&Event::Rewound { from: EntryId(3) }).unwrap();
        assert_eq!(transcript.entries().count(), 0);
    }

    fn cite(id: u64, at: u64) -> Event {
        Event::Cited {
            id: EntryId(id),
            citation: Citation {
                at,
                uri: "https://docs.rs".into(),
                name: "docs.rs".into(),
                title: None,
                description: None,
            },
        }
    }

    /// OpenSpec change `agents-ui-reference-gaps`, decision 3: a citation
    /// goes on an agent message at a character boundary of its text, the
    /// end included, and counts in the entry's size; the fold refuses one
    /// past the end, inside a character, on another kind of entry, or past
    /// `MAX_CITATIONS`, changing nothing.
    #[test]
    fn a_citation_goes_on_an_agent_message_within_its_text() {
        let mut transcript = fold(&[added(1, agent("é and")), added(2, Entry::Relayed { text: "x".into() })]).unwrap();
        let before = transcript.encoded_len();
        transcript.apply(&cite(1, 0)).unwrap();
        transcript.apply(&cite(1, 6)).unwrap();
        let (_, entry) = transcript.entries().next().unwrap();
        assert_eq!(entry.citations().iter().map(|citation| citation.at).collect::<Vec<_>>(), [0, 6]);
        assert!(transcript.encoded_len() > before, "the citations count");
        let size: usize = transcript.entries().map(|(_, entry)| entry.measure()).sum();
        assert_eq!(transcript.encoded_len(), size);

        let held = transcript.clone();
        let refusals = [
            (cite(1, 7), FoldError::CitationOutOfRange { id: EntryId(1), at: 7, len: 6 }),
            (cite(1, 1), FoldError::CitationOutOfRange { id: EntryId(1), at: 1, len: 6 }),
            (cite(2, 0), FoldError::NotAnAgentMessage { id: EntryId(2) }),
            (cite(3, 0), FoldError::UnknownEntry { id: EntryId(3) }),
        ];
        for (event, error) in refusals {
            assert_eq!(transcript.apply(&event), Err(error), "{event:?}");
            assert_eq!(transcript, held);
        }
        for _ in 2..MAX_CITATIONS {
            transcript.apply(&cite(1, 6)).unwrap();
        }
        assert_eq!(transcript.apply(&cite(1, 6)), Err(FoldError::TooManyCitations { id: EntryId(1) }));
    }

    /// A replay sends each citation after the piece reaching its `at`, so
    /// a long agent message with citations through it folds back to the
    /// same entry, and so does every page of it.
    #[test]
    fn an_agent_message_with_citations_replays_to_the_same_entry() {
        let text = "ab".repeat(TEXT_CHUNK);
        let ats = [0, 3, TEXT_CHUNK as u64, TEXT_CHUNK as u64 + 1, 2 * TEXT_CHUNK as u64, text.len() as u64];
        let mut events = vec![added(1, agent(&text))];
        events.extend(ats.iter().map(|&at| cite(1, at)));
        let transcript = fold(&events).unwrap();
        let replay = transcript.replay();
        assert!(replay.iter().filter(|event| matches!(event, Event::Appended { .. })).count() == 1);
        assert_eq!(fold(&replay).unwrap(), transcript);
        for budget in [0, 1024, PAGE_BYTES] {
            let page = fold(&transcript.page(budget)).unwrap();
            assert_eq!(page.entries().collect::<Vec<_>>(), transcript.entries().collect::<Vec<_>>());
        }
    }

    /// OpenSpec change `agents-absorb-cost`: the zone copies the entries a
    /// change added from the first of them on. Held ids are contiguous, so
    /// an id between two held ones can't be made; an id below what is held
    /// starts at the first, and one past the end gives nothing.
    #[test]
    fn entries_from_starts_at_the_id_or_the_next_held_one() {
        let mut events: Vec<Event> = (1..=6).map(|n| added(n, agent(&n.to_string()))).collect();
        events.push(Event::Trimmed {
            through: EntryId(2),
            dropped: 2,
        });
        let transcript = fold(&events).unwrap();
        let ids = |from: u64| -> Vec<u64> { transcript.entries_from(EntryId(from)).map(|(id, _)| id.0).collect() };
        assert_eq!(ids(4), [4, 5, 6], "an id held");
        assert_eq!(ids(3), [3, 4, 5, 6], "the first held");
        assert_eq!(ids(1), [3, 4, 5, 6], "an id trimmed away");
        assert_eq!(ids(0), [3, 4, 5, 6], "an id below everything");
        assert_eq!(ids(6), [6], "the last");
        assert!(ids(7).is_empty(), "past the end");
        let (_, entry) = transcript.entries_from(EntryId(5)).next().unwrap();
        assert_eq!(entry, &agent("5"));

        let paged = fold(&[window(10, 9), added(10, agent("a")), added(11, agent("b"))]).unwrap();
        let ids: Vec<u64> = paged.entries_from(EntryId(4)).map(|(id, _)| id.0).collect();
        assert_eq!(ids, [10, 11], "an id below the window");
    }

    #[test]
    fn a_tool_changes_by_id_and_only_in_the_fields_given() {
        let mut transcript = fold(&[added(1, tool("call_1")), added(2, tool("call_2"))]).unwrap();
        transcript
            .apply(&changed(2, None, None, Some(ToolStatus::Completed)))
            .unwrap();
        transcript
            .apply(&changed(1, Some("Edit notes.md"), Some(ToolKind::Edit), None))
            .unwrap();
        assert_eq!(
            transcript.entry(EntryId(1)),
            Some(&Entry::tool(
                "call_1".into(),
                "Edit notes.md".into(),
                ToolKind::Edit,
                ToolStatus::Pending,
            ))
        );
        assert_eq!(
            transcript.entry(EntryId(2)),
            Some(&Entry::tool(
                "call_2".into(),
                "Read notes.md".into(),
                ToolKind::Read,
                ToolStatus::Completed,
            ))
        );
    }

    #[test]
    fn an_answer_goes_only_on_a_permission_entry() {
        let outcome = PermissionOutcome::Selected {
            option: "allow-once".into(),
        };
        let mut transcript = fold(&[added(1, agent("hi")), added(2, permission())]).unwrap();
        let before = transcript.clone();
        assert_eq!(
            transcript.apply(&Event::Answered {
                id: EntryId(1),
                outcome: outcome.clone(),
            }),
            Err(FoldError::NotAPermission { id: EntryId(1) })
        );
        assert_eq!(transcript, before, "a refused event changes nothing");
        transcript
            .apply(&Event::Answered {
                id: EntryId(2),
                outcome: outcome.clone(),
            })
            .unwrap();
        let Some(Entry::Permission { outcome: kept, .. }) = transcript.entry(EntryId(2)) else {
            panic!("not a permission entry");
        };
        assert_eq!(kept, &Some(outcome));
    }

    /// OpenSpec change `agents-form-elicitation`, task 1.4: a `Replied`
    /// goes only on a waiting question, once, and grows the log's measure
    /// by its values.
    #[test]
    fn a_reply_goes_only_on_a_waiting_question() {
        let mut transcript = fold(&[added(1, permission()), added(2, question(None))]).unwrap();
        let before = transcript.clone();
        assert_eq!(
            transcript.apply(&Event::Replied { id: EntryId(1), outcome: QuestionOutcome::Skipped }),
            Err(FoldError::NotAQuestion { id: EntryId(1) })
        );
        assert_eq!(
            transcript.apply(&Event::Answered { id: EntryId(2), outcome: PermissionOutcome::Cancelled }),
            Err(FoldError::NotAPermission { id: EntryId(2) })
        );
        assert_eq!(
            transcript.apply(&Event::Replied { id: EntryId(3), outcome: QuestionOutcome::Skipped }),
            Err(FoldError::UnknownEntry { id: EntryId(3) })
        );
        assert_eq!(transcript, before, "a refused event changes nothing");
        transcript.apply(&Event::Replied { id: EntryId(2), outcome: answered() }).unwrap();
        let Some(Entry::Question { outcome, .. }) = transcript.entry(EntryId(2)) else {
            panic!("not a question");
        };
        assert_eq!(outcome, &Some(answered()));
        assert!(transcript.encoded_len() > before.encoded_len());
        assert_eq!(transcript.encoded_len(), fold(&transcript.replay()).unwrap().encoded_len());
        let answered_once = transcript.clone();
        assert_eq!(
            transcript.apply(&Event::Replied { id: EntryId(2), outcome: QuestionOutcome::Cancelled }),
            Err(FoldError::AlreadyReplied { id: EntryId(2) })
        );
        assert_eq!(transcript, answered_once);
        assert_eq!(FoldError::NotAQuestion { id: EntryId(1) }.to_string(), "entry 1 isn't a question");
        assert_eq!(
            FoldError::AlreadyReplied { id: EntryId(2) }.to_string(),
            "question 2 was already answered"
        );
    }

    /// Task 1.4: a replay sends a question as it stands, its outcome in
    /// its `Added`, and folds back to the log.
    #[test]
    fn a_replay_carries_a_question_with_its_outcome() {
        for outcome in [
            answered(),
            QuestionOutcome::Skipped,
            QuestionOutcome::Cancelled,
            QuestionOutcome::Withdrawn,
        ] {
            let transcript = fold(&[
                added(1, tool("call_1")),
                added(2, question(Some("call_1"))),
                Event::Replied { id: EntryId(2), outcome: outcome.clone() },
                added(3, question(None)),
            ])
            .unwrap();
            let replay = transcript.replay();
            let Some(Event::Added { entry: Entry::Question { outcome: replayed, .. }, .. }) = replay.get(1) else {
                panic!("{replay:?}");
            };
            assert_eq!(replayed, &Some(outcome.clone()));
            assert!(!replay.iter().any(|event| matches!(event, Event::Replied { .. })));
            assert_eq!(fold(&replay), Ok(transcript));
        }
    }

    #[test]
    fn queue_sets_the_slot_from_any_slot_and_never_fails() {
        let slots = [
            Slot::Empty,
            Slot::waiting("next"),
            Slot::held(
                "held",
                HoldReason::Stopped {
                    stop: StopReason::MaxTokens,
                },
            ),
            Slot::held("unsure", HoldReason::Unconfirmed),
            Slot::sending("steered", SendingHow::Steering),
            Slot::sending("stopping", SendingHow::Stopping),
        ];
        for from in &slots {
            for to in &slots {
                let mut transcript = Transcript::new();
                transcript
                    .apply(&Event::Queue { slot: from.clone() })
                    .unwrap();
                transcript
                    .apply(&Event::Queue { slot: to.clone() })
                    .unwrap();
                assert_eq!(transcript.slot(), to);
            }
        }
    }

    #[test]
    fn every_fold_error_is_returned_and_changes_nothing() {
        let base = fold(&[
            added(1, agent("a")),
            added(2, tool("call_1")),
            added(3, permission()),
            Event::Answered {
                id: EntryId(3),
                outcome: PermissionOutcome::Cancelled,
            },
            added(
                4,
                Entry::Notice {
                    level: NoticeLevel::Info,
                    weight: NoticeWeight::Normal,
                    text: "n".into(),
                },
            ),
            Event::Trimmed {
                through: EntryId(1),
                dropped: 1,
            },
        ])
        .unwrap();
        let cases = [
            (
                added(9, agent("x")),
                FoldError::OutOfOrder {
                    id: EntryId(9),
                    expected: EntryId(5),
                },
            ),
            (
                added(4, agent("x")),
                FoldError::OutOfOrder {
                    id: EntryId(4),
                    expected: EntryId(5),
                },
            ),
            (
                Event::Appended {
                    id: EntryId(1),
                    text: "trimmed".into(),
                },
                FoldError::UnknownEntry { id: EntryId(1) },
            ),
            (
                Event::Appended {
                    id: EntryId(7),
                    text: "never added".into(),
                },
                FoldError::UnknownEntry { id: EntryId(7) },
            ),
            (
                Event::Appended {
                    id: EntryId(2),
                    text: "x".into(),
                },
                FoldError::NotAppendable { id: EntryId(2) },
            ),
            (
                Event::Appended {
                    id: EntryId(4),
                    text: "x".into(),
                },
                FoldError::NotAppendable { id: EntryId(4) },
            ),
            (
                changed(3, None, None, Some(ToolStatus::Failed)),
                FoldError::NotATool { id: EntryId(3) },
            ),
            (
                Event::Answered {
                    id: EntryId(2),
                    outcome: PermissionOutcome::Cancelled,
                },
                FoldError::NotAPermission { id: EntryId(2) },
            ),
            (
                Event::Answered {
                    id: EntryId(3),
                    outcome: PermissionOutcome::Cancelled,
                },
                FoldError::AlreadyAnswered { id: EntryId(3) },
            ),
            (
                Event::Trimmed {
                    through: EntryId(5),
                    dropped: 4,
                },
                FoldError::TrimPastEnd {
                    through: EntryId(5),
                    next: EntryId(5),
                },
            ),
            (
                Event::Trimmed {
                    through: EntryId(1),
                    dropped: 1,
                },
                FoldError::TrimBehind {
                    through: EntryId(1),
                    trimmed: EntryId(1),
                },
            ),
            (
                Event::Cleared { through: EntryId(5), listed: false },
                FoldError::ClearPastEnd {
                    through: EntryId(5),
                    next: EntryId(5),
                },
            ),
            (
                Event::Cleared { through: EntryId(0), listed: false },
                FoldError::ClearBehind {
                    through: EntryId(0),
                    gone: EntryId(1),
                },
            ),
        ];
        for (event, error) in cases {
            let mut transcript = base.clone();
            assert_eq!(transcript.apply(&event), Err(error.clone()), "{event:?}");
            assert_eq!(transcript, base, "{event:?} changed the log");
            assert!(!error.to_string().is_empty());
        }
    }

    #[test]
    fn activity_follows_the_table_for_every_row() {
        let failed = || TurnState::failed("m");
        let rows = [
            (AgentState::starting(), TurnState::Idle, Activity::Working),
            (AgentState::Choosing { message: None }, TurnState::Idle, Activity::Idle),
            (ready(), TurnState::Working, Activity::Working),
            (ready(), TurnState::Cancelling, Activity::Working),
            (ready(), TurnState::Blocked, Activity::Blocked),
            (ready(), ended(StopReason::EndTurn), Activity::Done),
            (ready(), TurnState::Idle, Activity::Idle),
            (ready(), ended(StopReason::Cancelled), Activity::Idle),
            (ready(), ended(StopReason::MaxTokens), Activity::Error),
            (ready(), ended(StopReason::MaxTurnRequests), Activity::Error),
            (ready(), ended(StopReason::Refusal), Activity::Error),
            (
                ready(),
                ended(StopReason::Other {
                    name: "later".into(),
                }),
                Activity::Error,
            ),
            (ready(), failed(), Activity::Error),
            (
                AgentState::LoginRequired {
                    message: "log in".into(),
                    methods: Vec::new(),
                },
                failed(),
                Activity::Error,
            ),
            (
                AgentState::LoginRequired {
                    message: "log in".into(),
                    methods: vec![agent_method("chat-gpt", "ChatGPT")],
                },
                TurnState::Idle,
                Activity::Error,
            ),
            (
                AgentState::LoggingIn {
                    method: "chat-gpt".into(),
                    name: "ChatGPT".into(),
                },
                TurnState::Idle,
                Activity::Working,
            ),
            (
                AgentState::LoggingIn {
                    method: "chat-gpt".into(),
                    name: "ChatGPT".into(),
                },
                failed(),
                Activity::Working,
            ),
            (
                AgentState::Failed {
                    message: "m".into(),
                },
                TurnState::Working,
                Activity::Error,
            ),
            (
                AgentState::Exited {
                    code: Some(1),
                    stderr: String::new(),
                },
                ended(StopReason::EndTurn),
                Activity::Error,
            ),
            (
                AgentState::Lost {
                    message: "its holder ended".into(),
                },
                TurnState::failed("the agent exited"),
                Activity::Error,
            ),
        ];
        for (agent, turn, activity) in rows {
            let transcript = with(agent.clone(), turn.clone());
            assert_eq!(transcript.activity(), activity, "{agent:?}, {turn:?}");
        }
    }

    /// OpenSpec change `agents-prompt-paste-attachment`, task 1.3: a user
    /// entry keeps its attachments' places while its text arrives in
    /// pieces, a place past the first piece included, and the replay gives
    /// both back.
    #[test]
    fn a_placed_prompt_folds_across_its_pieces() {
        let (before, after) = ("é".repeat(TEXT_CHUNK / 2), " and fix it".repeat(TEXT_CHUNK / 8));
        let text = format!("{before}{after}");
        let link = |at| Attachment::Link { path: "a.rs".into(), name: "a.rs".into(), at };
        let attachments = vec![link(Some(before.len() as u64)), link(Some(text.len() as u64)), link(None)];
        let entry = Entry::User { text: text.clone(), attachments: attachments.clone(), point: None, steered: false };
        let log = fold(&[added(1, entry.clone())]).unwrap();
        let replay = log.replay();
        assert!(replay.iter().filter(|event| matches!(event, Event::Appended { .. })).count() > 1);
        let Some(Event::Added { entry: Entry::User { text: first, attachments: sent, .. }, .. }) = replay
            .iter()
            .find(|event| matches!(event, Event::Added { .. }))
        else {
            panic!("no user entry");
        };
        assert!(first.len() < text.len() && *sent == attachments);
        assert_eq!(fold(&replay).unwrap().entry(EntryId(1)), Some(&entry));
    }

    #[test]
    fn the_slot_doesnt_change_the_activity() {
        for slot in [
            Slot::waiting("w"),
            Slot::held("h", HoldReason::Cancelled),
        ] {
            let mut transcript = with(ready(), ended(StopReason::EndTurn));
            transcript.apply(&Event::Queue { slot }).unwrap();
            assert_eq!(transcript.activity(), Activity::Done);
        }
    }

    #[test]
    fn trimming_keeps_the_newest_entries_and_its_event_drops_the_same_ones() {
        let events: Vec<Event> = (1..=10)
            .map(|id| added(id, agent(&"x".repeat(100))))
            .collect();
        let mut trimmed = fold(&events).unwrap();
        let mut copy = trimmed.clone();
        let one = trimmed
            .entries()
            .next()
            .map(|(_, entry)| entry.measure())
            .unwrap();
        let event = trimmed.trim_to(one * 3).expect("over the limit");
        assert_eq!(
            event,
            Event::Trimmed {
                through: EntryId(7),
                dropped: 7
            }
        );
        let kept: Vec<EntryId> = trimmed.entries().map(|(id, _)| id).collect();
        assert_eq!(kept, [EntryId(8), EntryId(9), EntryId(10)]);
        assert!(trimmed.encoded_len() <= one * 3);
        assert_eq!(trimmed.dropped(), 7);
        copy.apply(&event).unwrap();
        assert_eq!(copy, trimmed);
        // Within the limit, nothing is dropped.
        assert_eq!(trimmed.trim_to(one * 3), None);
        // The newest entry stays even when it alone is over the limit.
        let event = trimmed.trim_to(0).unwrap();
        assert_eq!(
            event,
            Event::Trimmed {
                through: EntryId(9),
                dropped: 2
            }
        );
        assert_eq!(trimmed.entries().count(), 1);
        assert_eq!(trimmed.dropped(), 9);
        assert_eq!(trimmed.trim_to(0), None);
        assert_eq!(fold(&trimmed.replay()), Ok(trimmed));
    }

    #[test]
    fn the_encoded_length_follows_appends_and_changes() {
        let mut transcript = fold(&[
            added(1, agent("a\"b")),
            Event::Appended {
                id: EntryId(1),
                text: "\n\u{1}\\é".into(),
            },
            added(2, tool("call_1")),
            changed(
                2,
                Some("a longer title than before"),
                None,
                Some(ToolStatus::InProgress),
            ),
            added(3, permission()),
        ])
        .unwrap();
        transcript
            .apply(&Event::Answered {
                id: EntryId(3),
                outcome: PermissionOutcome::Cancelled,
            })
            .unwrap();
        assert_eq!(transcript.encoded_len(), measured(&transcript));
    }

    #[test]
    fn the_login_states_fold_and_replay_as_the_agents_state() {
        let required = AgentState::LoginRequired {
            message: "log in".into(),
            methods: vec![agent_method("chat-gpt", "ChatGPT"), terminal_method()],
        };
        let logging_in = AgentState::LoggingIn {
            method: "chat-gpt".into(),
            name: "ChatGPT".into(),
        };
        let mut transcript = with(required.clone(), TurnState::Idle);
        assert_eq!(transcript.agent(), &required);
        assert_eq!(fold(&transcript.replay()), Ok(transcript.clone()));
        transcript
            .apply(&Event::Agent {
                state: logging_in.clone(),
            })
            .unwrap();
        assert_eq!(transcript.agent(), &logging_in);
        assert_eq!(transcript.replay().last(), Some(&Event::Agent { state: logging_in }));
        assert_eq!(fold(&transcript.replay()), Ok(transcript));
    }

    #[test]
    fn tool_items_replace_from_their_index_and_refuse_past_the_end() {
        let mut transcript = fold(&[added(1, tool("c1")), added(2, agent("a"))]).unwrap();
        transcript
            .apply(&items(1, 0, vec![text_item("a"), text_item("b")]))
            .unwrap();
        assert_eq!(content_of(&transcript, 1), [text_item("a"), text_item("b")]);
        // Appended at the length.
        transcript.apply(&items(1, 2, vec![diff_item()])).unwrap();
        assert_eq!(content_of(&transcript, 1).len(), 3);
        // Replaced from 1.
        transcript.apply(&items(1, 1, vec![text_item("c")])).unwrap();
        assert_eq!(content_of(&transcript, 1), [text_item("a"), text_item("c")]);
        assert_eq!(transcript.encoded_len(), measured(&transcript));
        // Cleared.
        transcript.apply(&items(1, 0, Vec::new())).unwrap();
        assert_eq!(content_of(&transcript, 1), []);
        assert_eq!(transcript.encoded_len(), measured(&transcript));

        transcript.apply(&items(1, 0, vec![output_item(None)])).unwrap();
        let base = transcript.clone();
        for (event, error) in [
            (
                items(1, 2, vec![text_item("x")]),
                FoldError::ItemsOutOfRange {
                    id: EntryId(1),
                    from: 2,
                    len: 1,
                },
            ),
            (
                items(2, 0, Vec::new()),
                FoldError::NotATool { id: EntryId(2) },
            ),
            (
                output(2, 0, "x", None),
                FoldError::NotATool { id: EntryId(2) },
            ),
            (
                output(1, 1, "x", None),
                FoldError::NotAnOutput {
                    id: EntryId(1),
                    item: 1,
                },
            ),
            (items(9, 0, Vec::new()), FoldError::UnknownEntry { id: EntryId(9) }),
        ] {
            let mut copy = base.clone();
            assert_eq!(copy.apply(&event), Err(error.clone()), "{event:?}");
            assert_eq!(copy, base, "{event:?} changed the log");
            assert!(!error.to_string().is_empty());
        }
        let mut copy = fold(&[added(1, tool("c1"))]).unwrap();
        copy.apply(&items(1, 0, vec![text_item("t")])).unwrap();
        let base = copy.clone();
        assert_eq!(
            copy.apply(&output(1, 0, "x", None)),
            Err(FoldError::NotAnOutput {
                id: EntryId(1),
                item: 0
            })
        );
        assert_eq!(copy, base);
    }

    #[test]
    fn tool_changed_sets_clears_and_keeps_the_new_fields() {
        let mut transcript = fold(&[added(1, tool("c1"))]).unwrap();
        let location = Location {
            path: "/p".into(),
            line: None,
        };
        transcript
            .apply(&Event::ToolChanged {
                id: EntryId(1),
                title: None,
                kind: None,
                status: None,
                locations: Some(vec![location.clone()]),
                input: Some(Some("in".into())),
                result: Some(Some("out".into())),
                more: Some(4),
                hint: None,
                backgrounded: false,
            })
            .unwrap();
        transcript
            .apply(&Event::ToolChanged {
                id: EntryId(1),
                title: None,
                kind: None,
                status: None,
                locations: None,
                input: Some(None),
                result: None,
                more: None,
                hint: None,
                backgrounded: false,
            })
            .unwrap();
        let Some(Entry::Tool {
            locations,
            input,
            result,
            more,
            ..
        }) = transcript.entry(EntryId(1))
        else {
            panic!()
        };
        assert_eq!(
            (locations, input, result, more),
            (&vec![location], &None, &Some("out".into()), &4)
        );
        assert_eq!(transcript.encoded_len(), measured(&transcript));
    }

    #[test]
    fn the_log_trims_large_tool_entries_whole() {
        let big = ToolItem::Text {
            text: "t".repeat(ITEM_LIMIT),
            cut: true,
        };
        let mut events = Vec::new();
        for id in 1..=40u64 {
            events.push(added(id, tool("c1")));
            events.push(items(id, 0, vec![big.clone(), big.clone(), big.clone()]));
        }
        let mut transcript = fold(&events).unwrap();
        let entry = transcript.encoded_len() / 40;
        assert!(entry > 3 * ITEM_LIMIT);
        let trimmed = transcript.trim_to(12 * entry).unwrap();
        assert_eq!(
            trimmed,
            Event::Trimmed {
                through: EntryId(28),
                dropped: 28
            }
        );
        assert_eq!(transcript.entries().count(), 12);
        assert_eq!(transcript.encoded_len(), measured(&transcript));
        assert_eq!(fold(&transcript.replay()), Ok(transcript));
    }

    #[test]
    fn commands_and_options_replace_whole_and_an_empty_list_clears() {
        let mut transcript = Transcript::new();
        let set = |transcript: &mut Transcript, event: Event| transcript.apply(&event).unwrap();
        set(&mut transcript, Event::commands(vec![compact(), compact()]));
        set(&mut transcript, Event::commands(vec![compact()]));
        assert_eq!(transcript.commands(), [compact()]);
        set(&mut transcript, Event::options(vec![mode_option("ask"), fast_option()]));
        set(&mut transcript, Event::options(vec![mode_option("code")]));
        assert_eq!(transcript.options(), [mode_option("code")]);
        set(&mut transcript, Event::commands(vec![]));
        set(&mut transcript, Event::options(vec![]));
        assert!(transcript.commands().is_empty() && transcript.options().is_empty());
        assert_eq!(transcript, Transcript::new());
    }

    // --- lists in pages (agents-bounds-no-silent-loss, decision 5) -------

    fn named(name: &str) -> SlashCommand {
        SlashCommand {
            name: name.into(),
            ..compact()
        }
    }

    fn commands_page(names: &[&str], index: u16, count: u16) -> Event {
        Event::Commands {
            commands: names.iter().map(|name| named(name)).collect(),
            page: ListPage { index, count },
        }
    }

    fn command_names(transcript: &Transcript) -> Vec<&str> {
        transcript.commands().iter().map(|command| command.name.as_str()).collect()
    }

    #[test]
    fn a_paged_list_is_held_whole_once_its_last_page_folds() {
        let mut transcript = Transcript::new();
        transcript.apply(&Event::commands(vec![named("old")])).unwrap();
        let first = transcript.apply_noting(&commands_page(&["a", "b"], 0, 3));
        assert_eq!(first, Ok(Folded { lists: false }));
        assert_eq!(command_names(&transcript), ["old"], "the held list stays until the last page");
        assert!(transcript.has_pending_list());
        assert_eq!(transcript.apply_noting(&commands_page(&["c"], 1, 3)), Ok(Folded { lists: false }));
        assert_eq!(command_names(&transcript), ["old"]);
        assert_eq!(transcript.apply_noting(&commands_page(&["d"], 2, 3)), Ok(Folded { lists: true }));
        assert_eq!(command_names(&transcript), ["a", "b", "c", "d"]);
        assert!(!transcript.has_pending_list());
        // A whole list says so too, and anything else doesn't.
        assert_eq!(transcript.apply_noting(&Event::commands(vec![])), Ok(Folded { lists: true }));
        assert_eq!(
            transcript.apply_noting(&Event::Turn { state: TurnState::Idle }),
            Ok(Folded { lists: false })
        );
    }

    #[test]
    fn a_page_out_of_order_or_past_its_count_is_refused_and_changes_nothing() {
        let mut transcript = Transcript::new();
        transcript.apply(&Event::commands(vec![named("old")])).unwrap();
        let refused = [
            // No first page.
            (
                commands_page(&["b"], 1, 2),
                FoldError::ListPageOutOfOrder { list: "commands", index: 1, count: 2 },
            ),
            (commands_page(&["a"], 0, 0), FoldError::BadListPage { list: "commands", index: 0, count: 0 }),
            (
                commands_page(&["a"], 0, MAX_LIST_PAGES as u16 + 1),
                FoldError::BadListPage { list: "commands", index: 0, count: MAX_LIST_PAGES as u16 + 1 },
            ),
            (commands_page(&["a"], 2, 2), FoldError::BadListPage { list: "commands", index: 2, count: 2 }),
        ];
        for (event, error) in refused {
            let before = transcript.clone();
            assert_eq!(transcript.apply(&event), Err(error.clone()), "{event:?}");
            assert_eq!(transcript, before);
            assert!(!error.to_string().is_empty());
        }
        // A page skipped, or one of another count, after a first page.
        transcript.apply(&commands_page(&["a"], 0, 3)).unwrap();
        let before = transcript.clone();
        assert_eq!(
            transcript.apply(&commands_page(&["c"], 2, 3)),
            Err(FoldError::ListPageOutOfOrder { list: "commands", index: 2, count: 3 })
        );
        assert_eq!(
            transcript.apply(&commands_page(&["b"], 1, 4)),
            Err(FoldError::ListPageOutOfOrder { list: "commands", index: 1, count: 4 })
        );
        assert_eq!(transcript, before);
        assert_eq!(command_names(&transcript), ["old"]);
    }

    #[test]
    fn a_list_replaced_mid_paging_never_mixes_with_the_next() {
        let mut transcript = Transcript::new();
        transcript.apply(&commands_page(&["a"], 0, 3)).unwrap();
        transcript.apply(&commands_page(&["b"], 1, 3)).unwrap();
        // A new first page drops the pending list.
        transcript.apply(&commands_page(&["x"], 0, 2)).unwrap();
        transcript.apply(&commands_page(&["y"], 1, 2)).unwrap();
        assert_eq!(command_names(&transcript), ["x", "y"]);
        // And so does a whole list.
        transcript.apply(&commands_page(&["a"], 0, 2)).unwrap();
        transcript.apply(&Event::commands(vec![named("z")])).unwrap();
        assert_eq!(command_names(&transcript), ["z"]);
        assert!(!transcript.has_pending_list());
        assert_eq!(
            transcript.apply(&commands_page(&["b"], 1, 2)),
            Err(FoldError::ListPageOutOfOrder { list: "commands", index: 1, count: 2 })
        );
    }

    #[test]
    fn more_continues_the_select_its_page_before_ended_with() {
        let choice = |value: &str| OptionChoice {
            value: value.into(),
            name: value.into(),
            description: None,
            group: None,
            efforts: None,
            mode: None,
        };
        let more = |option: &str, values: &[&str]| MoreChoices {
            option: option.into(),
            choices: values.iter().map(|value| choice(value)).collect(),
        };
        let mut transcript = Transcript::new();
        let mut model = mode_option("ask");
        model.id = "model".into();
        transcript
            .apply(&Event::Options { more: None, options: vec![fast_option(), model.clone()], page: ListPage { index: 0, count: 3 } })
            .unwrap();
        // `more` naming another option, or a toggle, is refused.
        for option in ["mode", "fast"] {
            assert_eq!(
                transcript.apply(&Event::Options {
                    more: Some(more(option, &["x"])),
                    options: vec![],
                    page: ListPage { index: 1, count: 3 },
                }),
                Err(FoldError::MoreUnmatched { option: option.into() })
            );
        }
        transcript
            .apply(&Event::Options {
                more: Some(more("model", &["x", "y"])),
                options: vec![],
                page: ListPage { index: 1, count: 3 },
            })
            .unwrap();
        transcript
            .apply(&Event::Options {
                more: Some(more("model", &["z"])),
                options: vec![mode_option("code")],
                page: ListPage { index: 2, count: 3 },
            })
            .unwrap();
        let OptionControl::Select { choices, .. } = &transcript.options()[1].kind else {
            panic!("{:?}", transcript.options());
        };
        let values: Vec<&str> = choices.iter().map(|choice| choice.value.as_str()).collect();
        assert_eq!(values, ["ask", "code", "x", "y", "z"]);
        assert_eq!(transcript.options()[2], mode_option("code"));
        // `more` on a first page, or on a whole list, has nothing to continue.
        assert_eq!(
            transcript.apply(&Event::Options { more: Some(more("model", &[])), options: vec![], page: ListPage::WHOLE }),
            Err(FoldError::MoreUnmatched { option: "model".into() })
        );
    }

    #[test]
    fn a_replay_sends_each_list_in_the_pages_it_came_in() {
        let commands: Vec<SlashCommand> = (0..200)
            .map(|n| SlashCommand {
                name: format!("c{n}"),
                description: "d".repeat(1024),
                ..compact()
            })
            .collect();
        let pages = crate::command_pages(&commands);
        assert!(pages.len() > 1);
        let mut server = Transcript::new();
        for page in &pages {
            server.apply(page).unwrap();
        }
        let replayed: Vec<Event> = server
            .replay()
            .into_iter()
            .filter(|event| matches!(event, Event::Commands { .. }))
            .collect();
        assert_eq!(replayed, pages);
        assert_eq!(fold(&server.replay()), Ok(server.clone()));
        // A page of the log within its budget is the replay; its lists too.
        let paged: Vec<Event> =
            server.page(1024).into_iter().filter(|event| matches!(event, Event::Commands { .. })).collect();
        assert_eq!(paged, pages);
    }

    #[test]
    fn a_plan_replaces_its_id_in_place_a_new_one_is_appended_and_a_removal_by_id() {
        let mut transcript = Transcript::new();
        let first = checklist("", &[("a", ItemStatus::Pending)]);
        let design = markdown_plan("design", "# Migration", None);
        let later = checklist("", &[("a", ItemStatus::Completed)]);
        for event in [
            Event::Plan { plan: first.clone() },
            Event::Plan { plan: design.clone() },
            Event::Plan { plan: later.clone() },
        ] {
            transcript.apply(&event).unwrap();
        }
        assert_eq!(transcript.plans(), [later.clone(), design.clone()], "first-set order");
        assert_eq!(transcript.plan("design"), Some(&design));
        assert_eq!(transcript.plan("x"), None);
        // An event applied twice gives the same state.
        let before = transcript.clone();
        transcript.apply(&Event::Plan { plan: later.clone() }).unwrap();
        assert_eq!(transcript, before);
        // A removal of an id no plan has changes nothing.
        transcript.apply(&Event::PlanRemoved { id: "x".into() }).unwrap();
        assert_eq!(transcript, before);
        transcript.apply(&Event::PlanRemoved { id: String::new() }).unwrap();
        transcript.apply(&Event::PlanRemoved { id: String::new() }).unwrap();
        assert_eq!(transcript.plans(), [design]);
        transcript.apply(&Event::PlanRemoved { id: "design".into() }).unwrap();
        assert_eq!(transcript, Transcript::new());
    }

    #[test]
    fn a_replay_of_a_log_with_plans_folds_to_it() {
        let mut transcript = fold(&[added(1, Entry::user("go"))]).unwrap();
        transcript
            .apply(&Event::Plan {
                plan: checklist("", &[("a", ItemStatus::InProgress)]),
            })
            .unwrap();
        transcript
            .apply(&Event::Plan {
                plan: markdown_plan("m", "text", Some("/p")),
            })
            .unwrap();
        let replay = transcript.replay();
        let plans: Vec<&Event> = replay.iter().filter(|event| matches!(event, Event::Plan { .. })).collect();
        assert_eq!(plans.len(), 2);
        assert_eq!(fold(&replay), Ok(transcript));
    }

    // Appended plan text (OpenSpec change `agents-air-codex`, decision 6).

    #[test]
    fn appended_plan_text_grows_the_markdown_plan_and_a_replay_sends_it_whole() {
        let mut transcript = Transcript::new();
        transcript
            .apply(&Event::Plan {
                plan: markdown_plan("p1", "1. Read it.", Some("/plan.md")),
            })
            .unwrap();
        let appended = Event::PlanAppended {
            id: "p1".into(),
            text: "\n2. Fix it.".into(),
            cut: false,
        };
        transcript.apply(&appended).unwrap();
        assert_eq!(
            transcript.plan("p1"),
            Some(&markdown_plan("p1", "1. Read it.\n2. Fix it.", Some("/plan.md")))
        );
        let replay = transcript.replay();
        assert!(!replay.iter().any(|event| matches!(event, Event::PlanAppended { .. })));
        assert_eq!(fold(&replay), Ok(transcript));
    }

    #[test]
    fn appended_plan_text_marks_the_plan_cut_and_a_later_append_keeps_it() {
        let mut transcript = Transcript::new();
        transcript
            .apply(&Event::Plan {
                plan: markdown_plan("p1", "1.", None),
            })
            .unwrap();
        for (text, cut) in [(" A", true), (" B", false)] {
            transcript
                .apply(&Event::PlanAppended {
                    id: "p1".into(),
                    text: text.into(),
                    cut,
                })
                .unwrap();
        }
        assert_eq!(
            transcript.plan("p1").map(|plan| &plan.body),
            Some(&PlanBody::Markdown {
                text: "1. A B".into(),
                path: None,
                cut: true,
            })
        );
    }

    #[test]
    fn appended_plan_text_for_no_plan_or_a_checklist_is_refused() {
        let mut transcript = Transcript::new();
        transcript
            .apply(&Event::Plan {
                plan: checklist("c", &[("a", ItemStatus::Pending)]),
            })
            .unwrap();
        let before = transcript.clone();
        let append = |id: &str| Event::PlanAppended {
            id: id.into(),
            text: "more".into(),
            cut: false,
        };
        assert_eq!(
            transcript.apply(&append("p9")),
            Err(FoldError::UnknownPlan { id: "p9".into() })
        );
        assert_eq!(
            transcript.apply(&append("c")),
            Err(FoldError::NotAMarkdownPlan { id: "c".into() })
        );
        assert_eq!(transcript, before);
    }

    // Message phases (OpenSpec change `agents-air-codex`, decision 3).

    #[test]
    fn an_agent_messages_phase_is_kept_through_appends_and_a_replay() {
        let mut transcript = fold(&[
            added(1, Entry::user("go")),
            added(2, Entry::agent_in("I'll ", Some(MessagePhase::Commentary))),
            Event::Appended {
                id: EntryId(2),
                text: "run it.".into(),
            },
            added(3, Entry::agent_in("Done.", Some(MessagePhase::FinalAnswer))),
            added(4, Entry::agent("Plain.")),
        ])
        .unwrap();
        assert_eq!(
            transcript.entry(EntryId(2)),
            Some(&Entry::agent_in("I'll run it.", Some(MessagePhase::Commentary)))
        );
        let replay = transcript.replay();
        assert_eq!(fold(&replay).as_ref(), Ok(&transcript));
        // A long commentary replays in pieces, its phase on the first.
        let long = "x".repeat(TEXT_CHUNK * 2 + 1);
        transcript
            .apply(&added(5, Entry::agent_in(long.clone(), Some(MessagePhase::Commentary))))
            .unwrap();
        let replay = transcript.replay();
        assert_eq!(fold(&replay).as_ref(), Ok(&transcript));
        assert_eq!(transcript.entry(EntryId(5)).and_then(Entry::phase), Some(MessagePhase::Commentary));
    }

    // The fold's bounds (OpenSpec change `agents-event-bounds`).

    /// A fold of a tool call update carrying 40 items and a 100 KiB raw
    /// input holds at most 32 items and a raw input of at most 16 KiB
    /// (B-7).
    #[test]
    fn a_fold_of_a_tool_update_past_the_bounds_holds_them() {
        let mut transcript = fold(&[added(1, tool("call_1"))]).unwrap();
        let raw = "x".repeat(100 * 1024);
        transcript
            .apply(&Event::ToolChanged {
                id: EntryId(1),
                title: None,
                kind: None,
                status: None,
                locations: None,
                input: Some(Some(raw)),
                result: None,
                more: None,
                hint: None,
                backgrounded: false,
            })
            .unwrap();
        let forty: Vec<ToolItem> = (0..40).map(|n| text_item(&format!("item {n}"))).collect();
        transcript.apply(&items(1, 0, forty)).unwrap();
        let Some(Entry::Tool {
            content,
            more,
            input,
            ..
        }) = transcript.entry(EntryId(1))
        else {
            panic!("no tool entry");
        };
        assert!(content.len() <= MAX_ITEMS, "{} items", content.len());
        assert!(*more >= 8, "more {more}");
        let input = input.as_deref().unwrap_or_default();
        assert!(input.len() <= RAW_LIMIT, "a raw input of {}", input.len());
        assert!(input.ends_with('…'));
    }

    /// A fold of grouped pieces equals a fold of one item an event, which is
    /// how a format 2 checkpoint written before replays its tool entries.
    #[test]
    fn a_fold_of_grouped_pieces_equals_a_fold_of_one_item_an_event() {
        let mut rng = XorShift::new(0xeb_0003);
        for _ in 0..300 {
            let content: Vec<ToolItem> =
                (0..rng.below(12)).map(|_| crate::fuzz::tool_item(&mut rng)).collect();
            let entry = tool_with("call_1", content, None);
            let log = fold(&[added(1, entry)]).unwrap();
            let Some(Entry::Tool { content, .. }) = log.entry(EntryId(1)) else {
                unreachable!()
            };
            let mut one_each = vec![added(1, tool("call_1"))];
            for (at, item) in content.iter().enumerate() {
                one_each.push(items(1, at as u32, vec![item.clone()]));
            }
            let mut header = fold(&one_each).unwrap();
            // The header's `more` is the entry's, as the replay's `Added`
            // carries it.
            if let Some(Entry::Tool { more, .. }) = log.entry(EntryId(1)) {
                header.apply(&Event::ToolChanged {
                    id: EntryId(1),
                    title: None,
                    kind: None,
                    status: None,
                    locations: None,
                    input: None,
                    result: None,
                    more: Some(*more),
                    hint: None,
                    backgrounded: false,
                })
                .unwrap();
            }
            assert_eq!(fold(&log.replay()).unwrap(), log);
            assert_eq!(header.entry(EntryId(1)), log.entry(EntryId(1)));
        }
    }

    // OpenSpec change `agents-air-extensions`, tasks 1.2 to 1.5.

    fn failure(revision: u64, severity: Severity, title: &str) -> Failure {
        Failure {
            incident: "t1:error".into(),
            revision,
            category: FailureCategory::Service,
            severity,
            title: title.into(),
            details: None,
            reason: None,
            actions: vec![FailureAction::Retry],
        }
    }

    fn revised(id: u64, failure: Failure) -> Event {
        Event::Revised { id: EntryId(id), failure }
    }

    /// Task 1.2: a revision replaces the failure in place, at its place,
    /// and counts in the log's measure.
    #[test]
    fn a_revision_replaces_a_failure_in_place() {
        let warning = failure(1, Severity::Warning, "Retrying Claude, attempt 1 of 10.");
        let error = Failure {
            details: Some("Claude is overloaded and the retries ran out.".into()),
            ..failure(2, Severity::Error, "Claude is overloaded.")
        };
        let transcript = fold(&[
            added(1, Entry::user("hi")),
            added(2, Entry::Failure(warning)),
            added(3, agent("ok")),
            revised(2, error.clone()),
        ])
        .unwrap();
        assert_eq!(transcript.entry(EntryId(2)), Some(&Entry::Failure(error)));
        assert_eq!(transcript.next_id(), EntryId(4));
        assert_eq!(transcript.encoded_len(), measured(&transcript));
        assert_eq!(fold(&transcript.replay()).unwrap(), transcript);
    }

    /// Task 1.2: the fold refuses a revision of an entry that isn't a
    /// failure, of one it doesn't hold, and one not above the entry's,
    /// changing nothing.
    #[test]
    fn the_fold_refuses_a_revision_of_another_kind_or_not_above_the_entrys() {
        let transcript = fold(&[
            added(1, Entry::Failure(failure(2, Severity::Warning, "a"))),
            added(2, agent("ok")),
        ])
        .unwrap();
        let refusals = [
            (
                revised(1, failure(2, Severity::Error, "b")),
                FoldError::StaleRevision { id: EntryId(1), revision: 2, held: 2 },
            ),
            (
                revised(1, failure(1, Severity::Error, "b")),
                FoldError::StaleRevision { id: EntryId(1), revision: 1, held: 2 },
            ),
            (revised(2, failure(3, Severity::Error, "b")), FoldError::NotAFailure { id: EntryId(2) }),
            (
                revised(1, Failure { incident: "t2:error".into(), ..failure(3, Severity::Error, "b") }),
                FoldError::OtherIncident { id: EntryId(1) },
            ),
            (revised(3, failure(3, Severity::Error, "b")), FoldError::UnknownEntry { id: EntryId(3) }),
        ];
        for (event, refusal) in refusals {
            let mut copy = transcript.clone();
            assert_eq!(copy.apply(&event), Err(refusal.clone()), "{event:?}");
            assert!(!refusal.to_string().is_empty());
            assert_eq!(copy, transcript, "a refused revision changed the log");
        }
    }

    fn compaction(summary: &str) -> Entry {
        Entry::Compaction {
            compaction: "c1".into(),
            status: CompactionStatus::InProgress,
            facts: CompactionFacts::default(),
            error: None,
            summary: summary.into(),
        }
    }

    fn compacted(id: u64, status: CompactionStatus, clear_summary: bool) -> Event {
        Event::Compacted {
            id: EntryId(id),
            status,
            facts: CompactionFacts {
                trigger: Some(CompactionTrigger::Automatic),
                before: Some(180_000),
                after: Some(42_000),
                took_ms: None,
            },
            error: None,
            clear_summary,
        }
    }

    /// Task 1.3: a compaction's summary grows by appends, and `Compacted`
    /// sets its status and facts.
    #[test]
    fn a_compaction_grows_by_appends_and_compacted_sets_its_status() {
        let transcript = fold(&[
            added(1, compaction("")),
            appended(1, "The user "),
            appended(1, "asked for notes."),
            compacted(1, CompactionStatus::Completed, false),
        ])
        .unwrap();
        let Some(Entry::Compaction { status, facts, summary, .. }) = transcript.entry(EntryId(1)) else {
            panic!("no compaction entry")
        };
        assert_eq!(status, &CompactionStatus::Completed);
        assert_eq!(facts.before, Some(180_000));
        assert_eq!(summary, "The user asked for notes.");
        assert_eq!(transcript.encoded_len(), measured(&transcript));
    }

    /// Task 1.3: a summary replacement clears the summary, then appends
    /// the new one; an error is set and cleared with the status.
    #[test]
    fn a_cleared_summary_is_replaced_by_the_appends_after_it() {
        let failed = Event::Compacted {
            id: EntryId(1),
            status: CompactionStatus::Failed,
            facts: CompactionFacts::default(),
            error: Some("context too large".into()),
            clear_summary: false,
        };
        let mut transcript = fold(&[added(1, compaction("old summary")), failed]).unwrap();
        let Some(Entry::Compaction { error, facts, .. }) = transcript.entry(EntryId(1)) else {
            panic!("no compaction entry")
        };
        assert_eq!((error.as_deref(), facts.is_empty()), (Some("context too large"), true));
        transcript.apply(&compacted(1, CompactionStatus::Completed, true)).unwrap();
        transcript.apply(&appended(1, "new summary")).unwrap();
        let Some(Entry::Compaction { error, summary, .. }) = transcript.entry(EntryId(1)) else {
            panic!("no compaction entry")
        };
        assert_eq!((error, summary.as_str()), (&None, "new summary"));
        assert_eq!(transcript.encoded_len(), measured(&transcript));
    }

    /// Task 1.3: a `Compacted` for another kind of entry is refused,
    /// changing nothing.
    #[test]
    fn a_compacted_of_another_kind_is_refused() {
        let transcript = fold(&[added(1, agent("ok")), added(2, Entry::Failure(failure(1, Severity::Error, "x")))]).unwrap();
        for id in [1, 2] {
            let mut copy = transcript.clone();
            assert_eq!(
                copy.apply(&compacted(id, CompactionStatus::Completed, false)),
                Err(FoldError::NotACompaction { id: EntryId(id) })
            );
            assert_eq!(copy, transcript);
        }
        assert_eq!(
            transcript.clone().apply(&compacted(3, CompactionStatus::Completed, false)),
            Err(FoldError::UnknownEntry { id: EntryId(3) })
        );
    }

    /// Task 1.3: a replay and a page of a compaction whose summary passes a
    /// chunk fold to the same entry.
    #[test]
    fn a_page_and_a_replay_of_a_compaction_fold_to_the_same_entry() {
        let summary = "é summary ".repeat(TEXT_CHUNK / 5);
        let mut log = fold(&[added(1, agent("before")), added(2, compaction(""))]).unwrap();
        for piece in chunks(&summary) {
            log.apply(&appended(2, piece)).unwrap();
        }
        log.apply(&compacted(2, CompactionStatus::Completed, false)).unwrap();
        let replay = log.replay();
        assert!(
            replay.iter().filter(|event| matches!(event, Event::Appended { id: EntryId(2), .. })).count() > 0,
            "the summary is split"
        );
        assert_eq!(fold(&replay).unwrap(), log);
        let page = fold(&log.page(1)).unwrap();
        assert_eq!(page.entry(EntryId(2)), log.entry(EntryId(2)));
        assert_eq!(page.window().map(|window| window.from), Some(EntryId(2)));
    }

    fn suggested(text: Option<&str>) -> Event {
        Event::Suggested {
            text: text.map(Into::into),
        }
    }

    /// Task 1.4: `Suggested` sets the prediction, a later one replaces it,
    /// and one without text clears it.
    #[test]
    fn suggested_sets_replaces_and_clears_the_prediction() {
        let mut transcript = Transcript::new();
        assert_eq!(transcript.suggestion(), None);
        transcript.apply(&suggested(Some("Run the tests"))).unwrap();
        assert_eq!(transcript.suggestion(), Some("Run the tests"));
        transcript.apply(&suggested(Some("Commit it"))).unwrap();
        assert_eq!(transcript.suggestion(), Some("Commit it"));
        transcript.apply(&suggested(None)).unwrap();
        assert_eq!(transcript.suggestion(), None);
    }

    /// Task 1.4: the prediction is in a replay and in a page after the
    /// window, outside the budget; none adds no event.
    #[test]
    fn the_prediction_is_carried_in_a_replay_and_a_page() {
        let mut log = long(6, 100);
        assert!(!log.replay().iter().any(|event| matches!(event, Event::Suggested { .. })));
        log.apply(&suggested(Some("Run the tests"))).unwrap();
        assert_eq!(log.replay().last(), Some(&suggested(Some("Run the tests"))));
        let page = log.page(1);
        assert!(matches!(page.first(), Some(Event::Window { .. })), "{page:?}");
        let copy = fold(&page).unwrap();
        assert!(copy.window().is_some());
        assert_eq!(copy.suggestion(), Some("Run the tests"));
        assert_eq!(fold(&log.replay()).unwrap(), log);
        // A fetch carries entries only.
        let fetched = log.fetch(copy.window().map_or(EntryId(1), |window| window.from), PAGE_BYTES);
        assert!(!fetched.events.iter().any(|event| matches!(event, Event::Suggested { .. })));
    }

    /// Task 1.5: a tool change's hint replaces the entry's, and one without
    /// it keeps it.
    #[test]
    fn a_tool_change_without_a_hint_keeps_the_entrys() {
        let hint = ToolHint::Command {
            description: "Run the tests".into(),
        };
        let with_hint = |hint: Option<ToolHint>| Event::ToolChanged {
            id: EntryId(1),
            title: None,
            kind: None,
            status: Some(ToolStatus::Completed),
            locations: None,
            input: None,
            result: None,
            more: None,
            hint,
            backgrounded: false,
        };
        let transcript = fold(&[added(1, tool("c1")), with_hint(Some(hint.clone())), with_hint(None)]).unwrap();
        let Some(Entry::Tool { hint: kept, status, .. }) = transcript.entry(EntryId(1)) else {
            panic!("no tool entry")
        };
        assert_eq!((kept, status), (&Some(hint), &ToolStatus::Completed));
        assert_eq!(transcript.encoded_len(), measured(&transcript));
        assert_eq!(fold(&transcript.replay()).unwrap(), transcript);
    }

    /// OpenSpec change `agents-clear-rename`, task 1.2: a clear drops the
    /// cleared conversation's entries, trimmed count, plans, slot,
    /// predicted prompt and turn, and keeps the conversation, commands and
    /// options for the events after it; the next entry's id carries on.
    /// The agent's own turn (`agents-form-elicitation`, decision 14): each
    /// state encodes as its name, folds, and a replay and a page carry it
    /// when it isn't idle.
    #[test]
    fn the_agent_turn_folds_and_rides_in_a_replay_and_a_page() {
        for (state, name) in [
            (AgentTurn::Idle, "idle"),
            (AgentTurn::Running, "running"),
            (AgentTurn::Stopping, "stopping"),
        ] {
            let event = Event::AgentTurn { state };
            let value = serde_json::json!({"event": "agent_turn", "state": name});
            assert_eq!(event.to_value(), value);
            assert_eq!(Event::from_value(&value), Ok(event.clone()));
            assert_eq!(event.kind(), "agent_turn");
            let transcript = fold(&[added(1, agent("a")), event, Event::Turn { state: ended(StopReason::EndTurn) }]).unwrap();
            assert_eq!(transcript.agent_turn(), state);
            let carried = |events: &[Event]| events.iter().any(|event| matches!(event, Event::AgentTurn { .. }));
            assert_eq!(carried(&transcript.replay()), state != AgentTurn::Idle, "{name}");
            assert_eq!(carried(&transcript.page(PAGE_BYTES)), state != AgentTurn::Idle, "{name}");
            assert_eq!(fold(&transcript.replay()).unwrap(), transcript);
            assert_eq!(fold(&transcript.page(1)).unwrap().agent_turn(), state);
        }
        assert!(Event::from_value(&serde_json::json!({"event": "agent_turn", "state": "paused"})).is_err());
        assert!(Event::from_value(&serde_json::json!({"event": "agent_turn"})).is_err());
        assert_eq!(Transcript::default().agent_turn(), AgentTurn::Idle);
    }

    fn a_child(thread: u32, state: ChildState) -> Child {
        Child {
            thread: ThreadId(thread),
            parent: None,
            name: format!("child {thread}"),
            task: "List the files".into(),
            call: None,
            state,
        }
    }

    fn a_task(id: &str, state: TaskState) -> BackgroundTask {
        BackgroundTask {
            id: id.into(),
            thread: None,
            name: "ping".into(),
            kind: TaskKind::Shell,
            description: None,
            summary: None,
            output: None,
            call: Some(EntryId(1)),
            state,
            stoppable: true,
        }
    }

    fn a_goal(status: GoalStatus) -> Goal {
        Goal {
            objective: "Ship".into(),
            status,
            tokens: Some(6149),
            budget: None,
            seconds: Some(17),
            actions: vec![GoalAction::Pause, GoalAction::Clear],
        }
    }

    /// OpenSpec change `agents-air-background-work`, task 1.3: a subagent
    /// and a task are set whole, a later one replacing the one with its
    /// thread or id in place and a new one going after the others; a task
    /// is removed by id, and a removal of one not held changes nothing.
    #[test]
    fn children_and_tasks_are_upserted_whole_and_tasks_removed_by_id() {
        let ended = ChildState::Ended { end: ChildEnd::Completed };
        let transcript = fold(&[
            Event::Child { child: a_child(1, ChildState::Running) },
            Event::Child { child: a_child(2, ChildState::Running) },
            Event::Child { child: a_child(1, ended.clone()) },
            Event::Task { task: a_task("t1", TaskState::Running) },
            Event::Task { task: a_task("t2", TaskState::Running) },
            Event::Task { task: a_task("t1", TaskState::Stopped) },
            Event::TaskRemoved { id: "t2".into() },
            Event::TaskRemoved { id: "nope".into() },
        ])
        .unwrap();
        assert_eq!(transcript.children(), [a_child(1, ended), a_child(2, ChildState::Running)]);
        assert_eq!(transcript.child(ThreadId(2)), Some(&a_child(2, ChildState::Running)));
        assert_eq!(transcript.child(ThreadId(3)), None);
        assert_eq!(transcript.tasks(), [a_task("t1", TaskState::Stopped)]);
        assert_eq!(transcript.task("t1").map(|task| task.state), Some(TaskState::Stopped));
        assert_eq!(transcript.task("t2"), None);
        assert_eq!(fold(&transcript.replay()).unwrap(), transcript);
    }

    /// Task 1.3: a goal is set and replaced whole, and `goal` left out
    /// clears it.
    #[test]
    fn a_goal_is_set_replaced_and_cleared() {
        let mut transcript = fold(&[Event::Goal { goal: Some(a_goal(GoalStatus::Active)) }]).unwrap();
        assert_eq!(transcript.goal(), Some(&a_goal(GoalStatus::Active)));
        transcript.apply(&Event::Goal { goal: Some(a_goal(GoalStatus::Complete)) }).unwrap();
        assert_eq!(transcript.goal().map(|goal| goal.status), Some(GoalStatus::Complete));
        assert_eq!(fold(&transcript.replay()).unwrap(), transcript);
        transcript.apply(&Event::Goal { goal: None }).unwrap();
        assert_eq!(transcript.goal(), None);
        assert!(!transcript.replay().iter().any(|event| matches!(event, Event::Goal { .. })));
    }

    /// OpenSpec change `agents-remote-control`, task 1.1: Remote Control's
    /// state is replaced whole and adds no entry, a replay and a page carry
    /// it and a fetch doesn't, and `state` left out, or a clear, makes it
    /// unknown.
    #[test]
    fn remote_controls_state_is_replaced_whole_and_adds_no_entry() {
        let link = RemoteLink::parse("https://claude.ai/code/session_1");
        assert!(link.is_some());
        let states = [
            RemoteControl::Changing { on: true },
            RemoteControl::On { link },
            RemoteControl::On { link: None },
            RemoteControl::Off,
        ];
        let mut server = Transcript::new();
        for n in 1..=10 {
            server.apply(&added(n, agent(&"x".repeat(100)))).unwrap();
        }
        assert_eq!(server.remote_control(), None);
        for state in states {
            let event = Event::RemoteControl { state: Some(state.clone()) };
            server.apply(&event).unwrap();
            assert_eq!((server.remote_control(), server.entries().count()), (Some(&state), 10));
            let replay = server.replay();
            assert_eq!(replay.last(), Some(&event));
            assert_eq!(fold(&replay).unwrap(), server);
            let copy = fold(&server.page(150)).unwrap();
            assert_eq!(copy.remote_control(), Some(&state));
            let fetched = server.fetch(copy.window().unwrap().from, 1 << 20);
            assert!(!fetched.events.contains(&event));
        }
        let mut cleared = server.clone();
        cleared.apply(&Event::Cleared { through: EntryId(10), listed: false }).unwrap();
        assert_eq!(cleared.remote_control(), None);
        server.apply(&Event::RemoteControl { state: None }).unwrap();
        assert_eq!(server.remote_control(), None);
        assert!(!server.replay().iter().any(|event| matches!(event, Event::RemoteControl { .. })));
    }

    /// OpenSpec change `agents-permission-rules`, task 3.1: the rules' state
    /// is replaced whole and adds no entry, a replay and a page carry it and a
    /// fetch doesn't, and it is the session's: a clear and a rewind leave it.
    #[test]
    fn the_rules_state_is_replaced_whole_and_outlasts_the_conversation() {
        let states = [
            RulesState { allow: 4, ask: 1, deny: 2, ..Default::default() },
            RulesState { allow: 4, ask: 1, deny: 2, paused: true, broken: Vec::new() },
            RulesState { deny: 2, broken: vec![RuleList::Global, RuleList::Profile], ..Default::default() },
        ];
        let mut server = Transcript::new();
        for n in 1..=10 {
            server.apply(&added(n, agent(&"x".repeat(100)))).unwrap();
        }
        assert_eq!(server.rules(), None);
        for state in states {
            let event = Event::Rules { state: Some(state.clone()) };
            server.apply(&event).unwrap();
            assert_eq!((server.rules(), server.entries().count()), (Some(&state), 10));
            let replay = server.replay();
            assert_eq!(replay.last(), Some(&event));
            assert_eq!(fold(&replay).unwrap(), server);
            let copy = fold(&server.page(150)).unwrap();
            assert_eq!(copy.rules(), Some(&state));
            assert!(!server.fetch(copy.window().unwrap().from, 1 << 20).events.contains(&event));
            let mut rewound = server.clone();
            rewound.apply(&Event::Rewound { from: EntryId(3) }).unwrap();
            assert_eq!(rewound.rules(), Some(&state));
            let mut cleared = server.clone();
            cleared.apply(&Event::Cleared { through: EntryId(10), listed: false }).unwrap();
            assert_eq!(cleared.rules(), Some(&state));
        }
        server.apply(&Event::Rules { state: None }).unwrap();
        assert_eq!(server.rules(), None);
        assert!(!server.replay().iter().any(|event| matches!(event, Event::Rules { .. })));
    }

    /// Whether a rule refused a request is the rule's to say, whatever the
    /// options of the entry are.
    #[test]
    fn a_ruled_request_is_refused_when_the_rule_denied_it() {
        let options = |kind| [PermissionOption { id: "a".into(), name: "A".into(), kind, cut: false }];
        for (decision, refused) in [(RuleDecision::Allow, false), (RuleDecision::Deny, true)] {
            let rule = RuleRef { list: RuleList::Global, number: 1, name: None, decision };
            let outcome = PermissionOutcome::Ruled { option: "a".into(), by: RuledBy::One(rule) };
            assert_eq!(outcome.refused(&[]), refused);
            for kind in [PermissionKind::AllowOnce, PermissionKind::RejectOnce] {
                assert_eq!(outcome.refused(&options(kind)), refused);
            }
        }
        // Several rules together only ever allow.
        let rules = [1, 2].map(|number| RuleRef { list: RuleList::Global, number, name: None, decision: RuleDecision::Allow });
        let outcome = PermissionOutcome::Ruled { option: "a".into(), by: RuledBy::Parts(AllowedParts::new(rules.to_vec()).unwrap()) };
        assert!(!outcome.refused(&[]) && !outcome.refused(&options(PermissionKind::RejectOnce)));
    }

    /// Task 1.3: a clear cuts the subagents, the tasks and the goal with
    /// the rest of the cleared conversation.
    #[test]
    fn a_clear_cuts_the_subagents_tasks_and_goal() {
        let mut transcript = fold(&[
            added(1, agent("a")),
            Event::Child { child: a_child(1, ChildState::Running) },
            Event::Task { task: a_task("t1", TaskState::Running) },
            Event::Goal { goal: Some(a_goal(GoalStatus::Active)) },
        ])
        .unwrap();
        transcript.apply(&Event::Cleared { through: EntryId(1), listed: false }).unwrap();
        assert!(transcript.children().is_empty());
        assert!(transcript.tasks().is_empty());
        assert_eq!(transcript.goal(), None);
    }

    /// An ask of `thread`'s entry `entry`, about call `c1` when `call`.
    fn an_ask(thread: u32, entry: u64, title: &str, call: Option<Entry>) -> Event {
        Event::Asked(Box::new(Ask {
            thread: ThreadId(thread),
            entry: EntryId(entry),
            request: Entry::Permission {
                call: Some("c1".into()),
                title: title.into(),
                description: None,
                asks: None,
                options: vec![PermissionOption {
                    id: "allow".into(),
                    name: "Allow".into(),
                    kind: PermissionKind::AllowOnce,
                    cut: false,
                }],
                outcome: None,
            },
            call,
        }))
    }

    fn asked_titles(transcript: &Transcript) -> Vec<(u32, u64, &str)> {
        transcript
            .asks()
            .iter()
            .map(|ask| {
                let Entry::Permission { title, .. } = &ask.request else {
                    panic!("{ask:?}")
                };
                (ask.thread.0, ask.entry.0, title.as_str())
            })
            .collect()
    }

    /// `agents-breadcrumb-menus` task 1.1: asks are held oldest first, one
    /// told again replaces the one held in its place, and a settled one
    /// goes; one settled that was never told changes nothing.
    #[test]
    fn asks_are_held_until_settled_and_one_never_told_changes_nothing() {
        let settled = |thread, entry| Event::AskSettled { thread: ThreadId(thread), entry: EntryId(entry) };
        let mut transcript = fold(&[an_ask(2, 5, "b", None), an_ask(1, 9, "a", None)]).unwrap();
        assert_eq!(asked_titles(&transcript), [(2, 5, "b"), (1, 9, "a")]);
        transcript.apply(&an_ask(2, 5, "b again", Some(tool("c1")))).unwrap();
        assert_eq!(asked_titles(&transcript), [(2, 5, "b again"), (1, 9, "a")]);
        assert_eq!(fold(&transcript.replay()).unwrap(), transcript);
        let before = transcript.clone();
        // Neither the thread nor the entry alone names it.
        for (thread, entry) in [(2, 9), (1, 5), (7, 7)] {
            transcript.apply(&settled(thread, entry)).unwrap();
        }
        assert_eq!(transcript, before);
        transcript.apply(&settled(2, 5)).unwrap();
        assert_eq!(asked_titles(&transcript), [(1, 9, "a")]);
        transcript.apply(&Event::Cleared { through: EntryId(1), listed: false }).unwrap();
        assert!(transcript.asks().is_empty(), "a clear takes them");
    }

    #[test]
    fn an_ask_that_isnt_an_unanswered_permission_is_refused() {
        let mut transcript = Transcript::new();
        let Event::Asked(ask) = an_ask(1, 2, "a", None) else {
            panic!("not an ask")
        };
        let mut answered = ask.clone();
        if let Entry::Permission { outcome, .. } = &mut answered.request {
            *outcome = Some(PermissionOutcome::Cancelled);
        }
        let mut message = ask.clone();
        message.request = agent("not a request");
        let mut call = ask;
        call.call = Some(agent("not a call"));
        for ask in [answered, message, call] {
            assert_eq!(
                transcript.apply(&Event::Asked(ask)),
                Err(FoldError::NotAnAsk { thread: ThreadId(1), entry: EntryId(2) })
            );
        }
        assert_eq!(transcript, Transcript::new());
    }

    /// `agents-mcp-server` task 2.2: a look completes a sent-files entry in
    /// place, once, and with the same files alone; the measure follows it,
    /// and a paged copy ignores one below its window.
    #[test]
    fn a_look_completes_its_sent_files_once_and_no_other_entry() {
        let paths = SentPath::all(&["/p/a.png", "/p/gone.png"]).unwrap();
        let looked = |id: u64, paths: &[SentPath]| Event::SentLooked {
            id: EntryId(id),
            files: paths
                .iter()
                .enumerate()
                .map(|(n, path)| {
                    let state = match n {
                        0 => SentState::There {
                            original: Original { path: Some("/real/a.png".into()), bytes: 2048, modified: Some(7) },
                            copy: SentCopy::NotKept { why: NotKept::NoRoom },
                        },
                        _ => SentState::NotShown { why: NotShown::Missing },
                    };
                    SentFile::new(path.clone(), state)
                })
                .collect(),
        };
        let sent = Entry::Sent { caption: None, files: SentFiles::Looking { files: paths.clone() } };
        let mut transcript = fold(&[added(1, agent("Here.")), added(2, sent), added(3, agent("Done."))]).unwrap();
        // Another kind, and other files.
        assert_eq!(transcript.apply(&looked(1, &paths)), Err(FoldError::NotSentFiles { id: EntryId(1) }));
        assert_eq!(transcript.apply(&looked(2, &paths[..1])), Err(FoldError::NotLooking { id: EntryId(2) }));
        assert_eq!(transcript.apply(&looked(9, &paths)), Err(FoldError::UnknownEntry { id: EntryId(9) }));
        // A copy whose window starts past it ignores the look.
        let mut paged = Transcript::new();
        for event in transcript.page(1) {
            paged.apply(&event).unwrap();
        }
        let before = paged.clone();
        paged.apply(&looked(2, &paths)).unwrap();
        assert_eq!(paged, before);

        transcript.apply(&looked(2, &paths)).unwrap();
        let Some(Entry::Sent { files: SentFiles::Looked { files }, .. }) = transcript.entry(EntryId(2)) else {
            panic!("not looked at");
        };
        assert_eq!(files.iter().map(SentFile::is_there).collect::<Vec<_>>(), [true, false]);
        assert_eq!(transcript.encoded_len(), measured(&transcript));
        let done = transcript.clone();
        assert_eq!(transcript.apply(&looked(2, &paths)), Err(FoldError::NotLooking { id: EntryId(2) }), "a second time");
        assert_eq!(transcript, done);
        assert_eq!(fold(&transcript.replay()).unwrap(), transcript, "a replay holds it as it is");
    }

    /// `agents-breadcrumb-menus` decision 5: a cut replaces its entry, and
    /// is refused when it is of another kind or would answer a request, so
    /// no cut approves anything; a paged copy ignores one below its window.
    #[test]
    fn a_cut_replaces_its_entry_and_never_answers_a_request() {
        let Event::Asked(ask) = an_ask(1, 2, "rm -r build", None) else {
            panic!("not an ask")
        };
        let mut transcript = fold(&[added(1, agent("a long message")), added(2, ask.request.clone())]).unwrap();
        transcript.apply(&Event::Cut { id: EntryId(1), entry: agent("message") }).unwrap();
        assert_eq!(transcript.entry(EntryId(1)), Some(&agent("message")));
        assert_eq!(transcript.encoded_len(), measured(&transcript));
        let before = transcript.clone();
        let with_outcome = |outcome| {
            let mut request = ask.request.clone();
            if let Entry::Permission { outcome: own, .. } = &mut request {
                *own = Some(outcome);
            }
            request
        };
        for entry in [
            agent("another kind"),
            with_outcome(PermissionOutcome::Cancelled),
            with_outcome(PermissionOutcome::AllowedByBrindle { option: "allow".into() }),
            with_outcome(PermissionOutcome::Ruled {
                option: "allow".into(),
                by: RuledBy::One(RuleRef { list: RuleList::Global, number: 1, name: None, decision: RuleDecision::Allow }),
            }),
            with_outcome(PermissionOutcome::Selected { option: "allow".into() }),
        ] {
            let cut = Event::Cut { id: EntryId(2), entry };
            assert_eq!(transcript.apply(&cut), Err(FoldError::NotACut { id: EntryId(2) }));
        }
        let gone = Event::Cut { id: EntryId(3), entry: agent("x") };
        assert_eq!(transcript.apply(&gone), Err(FoldError::UnknownEntry { id: EntryId(3) }));
        assert_eq!(transcript, before);
        let mut paged = fold(&transcript.page(1)).unwrap();
        assert!(paged.window().is_some());
        let held = paged.clone();
        paged.apply(&Event::Cut { id: EntryId(1), entry: agent("m") }).unwrap();
        assert_eq!(paged, held);
    }

    /// `agents-breadcrumb-menus` task 3.2: a subagent blocked on a person
    /// blocks the session while the agent is ready, whatever the main turn
    /// does; a running or ended one doesn't, nor any once the agent stopped.
    #[test]
    fn a_blocked_subagent_blocks_the_session_while_the_agent_is_ready() {
        let with_child = |agent: AgentState, turn: TurnState, state: ChildState| {
            let mut transcript = with(agent, turn);
            transcript.apply(&Event::Child { child: a_child(1, ChildState::Running) }).unwrap();
            transcript.apply(&Event::Child { child: a_child(2, state) }).unwrap();
            transcript.activity()
        };
        let ended_child = || ChildState::Ended { end: ChildEnd::Completed };
        for turn in [TurnState::Working, TurnState::Idle, ended(StopReason::EndTurn), TurnState::failed("m")] {
            assert_eq!(with_child(ready(), turn.clone(), ChildState::Blocked), Activity::Blocked, "{turn:?}");
        }
        assert_eq!(with_child(ready(), TurnState::Working, ended_child()), Activity::Working);
        assert_eq!(with_child(ready(), ended(StopReason::EndTurn), ChildState::Running), Activity::Done);
        let exited = AgentState::Exited { code: Some(0), stderr: String::new() };
        assert_eq!(with_child(exited, TurnState::Working, ChildState::Blocked), Activity::Error);
    }

    /// Task 1.3: the backgrounded mark is kept once set, through changes
    /// that leave it out, and rides in a replay.
    #[test]
    fn the_backgrounded_mark_is_kept_once_set() {
        let changed = |backgrounded: bool, status: ToolStatus| Event::ToolChanged {
            id: EntryId(1),
            title: None,
            kind: None,
            status: Some(status),
            locations: None,
            input: None,
            result: None,
            more: None,
            hint: None,
            backgrounded,
        };
        let transcript = fold(&[
            added(1, tool("c1")),
            changed(true, ToolStatus::Completed),
            changed(false, ToolStatus::Failed),
        ])
        .unwrap();
        let Some(Entry::Tool { backgrounded, status, .. }) = transcript.entry(EntryId(1)) else {
            panic!("no tool entry")
        };
        assert_eq!((*backgrounded, *status), (true, ToolStatus::Failed));
        assert_eq!(transcript.encoded_len(), measured(&transcript));
        assert_eq!(fold(&transcript.replay()).unwrap(), transcript);
        assert!(!changed(false, ToolStatus::Failed).to_value().as_object().is_some_and(|value| value.contains_key("backgrounded")));
    }

    /// Task 1.3: a replay and a page carry the subagents, tasks and goal
    /// after the plans, a page outside its budget, and a fetch none of
    /// them.
    #[test]
    fn a_replay_and_a_page_carry_the_background_work_and_a_fetch_none() {
        let mut server = Transcript::new();
        for n in 1..=10 {
            server.apply(&added(n, agent(&"x".repeat(100)))).unwrap();
        }
        let child = Event::Child { child: a_child(1, ChildState::Blocked) };
        let task = Event::Task { task: a_task("t1", TaskState::Running) };
        let goal = Event::Goal { goal: Some(a_goal(GoalStatus::Paused)) };
        for event in [&child, &task, &goal] {
            server.apply(event).unwrap();
        }
        let replay = server.replay();
        assert_eq!(replay[replay.len() - 3..], [child.clone(), task.clone(), goal.clone()]);
        let page = server.page(150);
        assert_eq!(page[page.len() - 3..], [child, task, goal]);
        let copy = fold(&page).unwrap();
        assert_eq!(copy, server.suffix(copy.window().unwrap().from));
        let fetched = server.fetch(copy.window().unwrap().from, 1 << 20);
        let background = |event: &Event| matches!(event, Event::Child { .. } | Event::Task { .. } | Event::Goal { .. });
        assert!(!fetched.events.iter().any(background));
        let mut prepended = copy.clone();
        prepended.prepend(&fetched.events, fetched.more).unwrap();
        assert_eq!((prepended.children(), prepended.tasks(), prepended.goal()), (server.children(), server.tasks(), server.goal()));
    }

    #[test]
    fn a_clear_drops_the_conversations_entries_and_what_was_its() {
        let plan = Plan {
            id: String::new(),
            body: PlanBody::Markdown { text: "1. Read".into(), path: None, cut: false },
        };
        let mut transcript = fold(&[
            added(1, agent("a")),
            added(2, agent("b")),
            added(3, agent("c")),
            Event::Trimmed { through: EntryId(1), dropped: 1 },
            Event::Conversation { conversation: conversation("old", Continuation::Resume) },
            Event::Agent { state: ready() },
            Event::Turn { state: ended(StopReason::EndTurn) },
            Event::AgentTurn { state: AgentTurn::Running },
            Event::Plan { plan },
            Event::Queue { slot: Slot::Held { text: "next".into(), reason: HoldReason::Cancelled, attachments: Vec::new() } },
            Event::Suggested { text: Some("Run the tests".into()) },
            Event::commands(vec![SlashCommand { name: "web".into(), description: String::new(), hint: None, skill: None, sets: None, prefix: false }]),
        ])
        .unwrap();
        transcript.apply(&Event::Cleared { through: EntryId(3), listed: false }).unwrap();
        assert_eq!(transcript.entries().count(), 0);
        assert_eq!(transcript.dropped(), 0, "the trimmed count goes with the conversation");
        assert_eq!(transcript.encoded_len(), 0);
        assert!(transcript.plans().is_empty());
        assert_eq!(transcript.slot(), &Slot::Empty);
        assert_eq!(transcript.suggestion(), None);
        assert_eq!(transcript.turn(), &TurnState::Idle);
        assert_eq!(transcript.agent_turn(), AgentTurn::Idle, "the agent's own turn ends with it");
        assert_eq!(transcript.conversation().map(|c| c.id.as_str()), Some("old"), "left to the next event");
        assert_eq!(transcript.commands().len(), 1);
        assert_eq!(transcript.agent(), &ready());
        assert_eq!(transcript.cleared_through(), Some(EntryId(3)));
        assert_eq!(transcript.next_id(), EntryId(4));
        transcript.apply(&added(4, agent("new"))).unwrap();
        assert_eq!(transcript.encoded_len(), measured(&transcript));
        // A replay starts with the cut, so a fresh copy numbers on.
        let replay = transcript.replay();
        assert_eq!(replay.first(), Some(&Event::Cleared { through: EntryId(3), listed: false }));
        assert_eq!(fold(&replay).unwrap(), transcript);
        // A later trim counts only what it dropped, and can't reach back.
        transcript.apply(&added(5, agent("newer"))).unwrap();
        transcript.apply(&Event::Trimmed { through: EntryId(4), dropped: 1 }).unwrap();
        assert_eq!(transcript.dropped(), 1);
        assert_eq!(fold(&transcript.replay()).unwrap(), transcript);
        let mut behind = transcript.clone();
        assert_eq!(
            behind.apply(&Event::Cleared { through: EntryId(3), listed: false }),
            Err(FoldError::ClearBehind { through: EntryId(3), gone: EntryId(4) })
        );
        // Clearing an empty conversation again is no error.
        let mut again = fold(&[Event::Cleared { through: EntryId(3), listed: false }]).unwrap();
        again.apply(&Event::Cleared { through: EntryId(3), listed: false }).unwrap();
        assert_eq!(again.next_id(), EntryId(4));
    }

    /// Task 1.2: random logs with clears among their changes rebuild from
    /// their replay.
    #[test]
    fn logs_with_clears_rebuild_from_their_replay() {
        let mut rng = crate::fuzz::XorShift::new(0xc1ea5);
        let mut seen = 0;
        for _ in 0..400 {
            let mut transcript = crate::fuzz::random_transcript(&mut rng);
            if rng.below(2) == 0 {
                let through = EntryId(transcript.next_id().0.saturating_sub(1));
                transcript.apply(&Event::Cleared { through, listed: true }).unwrap();
            }
            seen += usize::from(transcript.cleared_through().is_some());
            assert_eq!(fold(&transcript.replay()).unwrap(), transcript);
            assert_eq!(transcript.encoded_len(), measured(&transcript));
        }
        assert!(seen > 100, "{seen}");
    }

    fn point(cursor: &str, uses: PointUse) -> Point {
        Point {
            cursor: cursor.into(),
            uses,
        }
    }

    /// OpenSpec change `agents-air-session-management`, task 1.1: a point
    /// is set, replaced and cleared on a user entry, measured with it, and
    /// carried by the entry's `Added` in a replay; any other entry, or one
    /// the log doesn't have, refuses it.
    #[test]
    fn a_point_is_set_and_cleared_on_a_user_entry_only() {
        let mut transcript = fold(&[added(1, Entry::user("Say one")), added(2, agent("One")), added(3, Entry::user("Say two"))]).unwrap();
        let c2 = point("before:c2", PointUse::ForkAndRewind);
        transcript.apply(&Event::Pointed { id: EntryId(3), point: Some(c2.clone()) }).unwrap();
        assert_eq!(transcript.entry(EntryId(3)).and_then(Entry::point), Some(&c2));
        assert_eq!(transcript.encoded_len(), measured(&transcript));
        let replay = transcript.replay();
        assert!(replay.contains(&Event::Added {
            id: EntryId(3),
            entry: Entry::User { text: "Say two".into(), attachments: Vec::new(), point: Some(c2), steered: false },
        }));
        assert!(!replay.iter().any(|event| matches!(event, Event::Pointed { .. })));
        assert_eq!(fold(&replay).unwrap(), transcript);
        let c3 = point("before:c3", PointUse::Fork);
        transcript.apply(&Event::Pointed { id: EntryId(3), point: Some(c3.clone()) }).unwrap();
        assert_eq!(transcript.entry(EntryId(3)).and_then(Entry::point), Some(&c3));
        transcript.apply(&Event::Pointed { id: EntryId(3), point: None }).unwrap();
        assert_eq!(transcript.entry(EntryId(3)).and_then(Entry::point), None);
        assert_eq!(transcript.encoded_len(), measured(&transcript));
        for (id, error) in [
            (2, FoldError::NotAUserMessage { id: EntryId(2) }),
            (4, FoldError::UnknownEntry { id: EntryId(4) }),
        ] {
            let before = transcript.clone();
            assert_eq!(transcript.apply(&Event::Pointed { id: EntryId(id), point: None }), Err(error));
            assert_eq!(transcript, before);
        }
    }

    /// Task 1.1: a rewind drops `from` and every later entry with their
    /// points and the predicted prompt, keeps the plans, conversation,
    /// options, commands, slot and turn, and the next entry takes `from`'s
    /// id; its replay rebuilds it with no `Rewound`.
    #[test]
    fn a_rewind_cuts_the_log_from_its_entry_and_keeps_the_rest() {
        let plan = Plan {
            id: String::new(),
            body: PlanBody::Markdown { text: "1. Read".into(), path: None, cut: false },
        };
        let mut transcript = fold(&[
            added(1, Entry::user("one")),
            added(2, agent("One")),
            added(3, Entry::User { text: "two".into(), attachments: Vec::new(), point: Some(point("c2", PointUse::Rewind)), steered: false }),
            added(4, agent("Two")),
            added(5, Entry::user("three")),
            added(6, agent("Three")),
            Event::Conversation { conversation: conversation("s1", Continuation::Resume) },
            Event::Agent { state: ready() },
            Event::Turn { state: ended(StopReason::EndTurn) },
            Event::Plan { plan: plan.clone() },
            Event::Suggested { text: Some("Say four".into()) },
            Event::commands(vec![compact()]),
        ])
        .unwrap();
        transcript.apply(&Event::Rewound { from: EntryId(3) }).unwrap();
        assert_eq!(transcript.entries().map(|(id, _)| id.0).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(transcript.next_id(), EntryId(3));
        assert_eq!(transcript.encoded_len(), measured(&transcript));
        assert_eq!(transcript.plans(), [plan]);
        assert_eq!(transcript.conversation().map(|c| c.id.as_str()), Some("s1"));
        assert_eq!(transcript.commands().len(), 1);
        assert_eq!(transcript.agent(), &ready());
        assert_eq!(transcript.turn(), &ended(StopReason::EndTurn));
        assert_eq!(transcript.suggestion(), None, "it predicted a turn that was cut");
        let replay = transcript.replay();
        assert!(!replay.iter().any(|event| matches!(event, Event::Rewound { .. })));
        assert_eq!(fold(&replay).unwrap(), transcript);
        // The next entry takes the cut one's id.
        transcript.apply(&added(3, Entry::user("four"))).unwrap();
        assert_eq!(fold(&transcript.replay()).unwrap(), transcript);
        // A rewind at the next id, or behind a trim, is refused.
        for (event, error) in [
            (Event::Rewound { from: EntryId(4) }, FoldError::RewindPastEnd { from: EntryId(4), next: EntryId(4) }),
            (Event::Rewound { from: EntryId(9) }, FoldError::RewindPastEnd { from: EntryId(9), next: EntryId(4) }),
        ] {
            let before = transcript.clone();
            assert_eq!(transcript.apply(&event), Err(error));
            assert_eq!(transcript, before);
        }
        transcript.apply(&Event::Trimmed { through: EntryId(1), dropped: 1 }).unwrap();
        let before = transcript.clone();
        assert_eq!(
            transcript.apply(&Event::Rewound { from: EntryId(1) }),
            Err(FoldError::RewindBehind { from: EntryId(1), start: EntryId(2) })
        );
        assert_eq!(transcript, before);
        let mut fresh = Transcript::new();
        assert_eq!(
            fresh.apply(&Event::Rewound { from: EntryId(0) }),
            Err(FoldError::RewindBehind { from: EntryId(0), start: EntryId::FIRST })
        );
        // Rewinding every kept entry leaves the log empty, numbering on.
        transcript.apply(&Event::Rewound { from: EntryId(2) }).unwrap();
        assert_eq!(transcript.entries().count(), 0);
        assert_eq!(transcript.next_id(), EntryId(2));
        assert_eq!(fold(&transcript.replay()).unwrap(), transcript);
    }

    /// Task 1.1: on a paged copy, a rewind at or past the window cuts the
    /// held entries and keeps the window; below it, the window moves to
    /// the cut with fewer entries left to fetch, and goes when none are.
    #[test]
    fn a_rewind_on_a_paged_copy_moves_the_window_to_the_cut() {
        let at = |from: u64| {
            let mut copy = paged();
            copy.apply(&Event::Rewound { from: EntryId(from) }).unwrap();
            copy
        };
        let past = at(7);
        assert_eq!(past.window(), Some(Window { from: EntryId(5), earlier: 4 }));
        assert_eq!(past.entries().map(|(id, _)| id.0).collect::<Vec<_>>(), [5, 6]);
        let on = at(5);
        assert_eq!(on.window(), Some(Window { from: EntryId(5), earlier: 4 }));
        assert_eq!((on.entries().count(), on.next_id()), (0, EntryId(5)));
        let below = at(3);
        assert_eq!(below.window(), Some(Window { from: EntryId(3), earlier: 2 }));
        assert_eq!((below.entries().count(), below.next_id()), (0, EntryId(3)));
        let first = at(1);
        assert_eq!(first.window(), None);
        assert_eq!((first.entries().count(), first.next_id()), (0, EntryId(1)));
        // Each equals the server's log cut the same way, from its window.
        for from in [7, 5, 3, 1] {
            let mut server = long(8, 10);
            server.apply(&Event::Rewound { from: EntryId(from) }).unwrap();
            let copy = at(from);
            let held = copy.window().map_or(EntryId(0), |window| window.from);
            assert_eq!(copy, server.suffix(held), "{from}");
        }
    }

    /// A window that names fewer entries than lie between the log's start
    /// and it (one a server never pages, but a page may carry): a rewind
    /// from below the entries it names, or one that would empty it at an
    /// entry after the start, is refused and changes nothing, since the
    /// copy would number on from an id its replay can't rebuild. A cut
    /// inside the window still moves it, and every fold rebuilds from its
    /// replay.
    #[test]
    fn a_rewind_that_would_empty_a_window_after_the_logs_start_is_refused() {
        // The window names entries 4 and 5; the log starts at 1.
        let copy = fold(&[window(6, 2), added(6, agent("six")), added(7, agent("seven"))]).unwrap();
        assert_eq!(fold(&copy.replay()).unwrap(), copy);
        for (from, error) in [
            (4, FoldError::RewindUnnamed { from: EntryId(4), named: EntryId(4), start: EntryId(1) }),
            (2, FoldError::RewindUnnamed { from: EntryId(2), named: EntryId(4), start: EntryId(1) }),
        ] {
            let mut cut = copy.clone();
            assert_eq!(cut.apply(&Event::Rewound { from: EntryId(from) }), Err(error), "{from}");
            assert_eq!(cut, copy, "{from}");
        }
        let mut cut = copy.clone();
        cut.apply(&Event::Rewound { from: EntryId(5) }).unwrap();
        assert_eq!(cut.window(), Some(Window { from: EntryId(5), earlier: 1 }));
        assert_eq!((cut.entries().count(), cut.next_id()), (0, EntryId(5)));
        assert_eq!(fold(&cut.replay()).unwrap(), cut);
        // After a trim that agrees with it, the window empties at the start.
        let mut trimmed = copy.clone();
        trimmed.apply(&Event::Trimmed { through: EntryId(3), dropped: 3 }).unwrap();
        trimmed.apply(&Event::Rewound { from: EntryId(4) }).unwrap();
        assert_eq!(trimmed.window(), None);
        assert_eq!((trimmed.entries().count(), trimmed.next_id()), (0, EntryId(4)));
        assert_eq!(fold(&trimmed.replay()).unwrap(), trimmed);
    }
}
