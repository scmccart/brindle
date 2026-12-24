//! Step groups (OpenSpec change `agents-tool-steps`, decisions 1 and 4):
//! the runs of consecutive steps of a turn, drawn as AI Elements' Chain of
//! Thought, and their summary line's words. Pure: the model says what each
//! entry is to a run, and whether the turn is live; nothing here reads the
//! clock or the zone.

use std::collections::BTreeSet;

use crate::agent::tool;
use crate::agent::transcript::{Entry, EntryId, MessagePhase, ToolStatus};

/// What an entry is to a run of steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    /// A step: a tool call, a thought, a relayed text, a permission request
    /// or a question. `drawn` when it has a line of its own (a call a
    /// pending request or a waiting question stands in for, and an answered
    /// request whose call carries its answer, have none); `pending` for a
    /// request or a question not yet answered, saying which.
    Step { drawn: bool, pending: Option<Ask> },
    /// Any other entry: it ends a run.
    Cut,
    /// An entry that draws nothing and isn't a step (a notice the
    /// transcript level hides): runs go on through it.
    Skip,
}

/// What a pending step asks of the person: a permission, or an answer to
/// a question (OpenSpec change `agents-form-elicitation`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Permission,
    Question,
}

/// What the turn is doing, for the newest run: over, working (or waiting
/// on a permission), or stopping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::agent::model) enum Live {
    Over,
    Working,
    Stopping,
}

/// A run's state (decision 1): the newest thing of a working turn
/// (`Live`), the same with a request or a question in it pending
/// (`Waiting`, on its newest ask) or a cancel under way (`Stopping`), or
/// over (`Done`), with its drawn steps, its failed tool calls and its file
/// changes' lines summed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Live,
    Waiting(Ask),
    Stopping,
    Done { steps: usize, failed: usize, added: usize, removed: usize },
}

impl RunState {
    /// Whether the run is the newest thing of a working turn.
    pub fn live(self) -> bool {
        match self {
            Self::Live | Self::Waiting(_) | Self::Stopping => true,
            Self::Done { .. } => false,
        }
    }
}

/// One run of consecutive steps of a turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StepRun {
    /// Its first entry's id: what a user's choice to open or close it is
    /// kept by.
    pub key: EntryId,
    /// Its steps, in order.
    pub members: Vec<EntryId>,
    /// Its steps that have a line of their own, in order.
    pub drawn: Vec<EntryId>,
    /// What its newest pending request or question asks, if one is pending.
    pub pending: Option<Ask>,
    pub state: RunState,
    /// Whether the run stands for the turn's working row: it is the newest
    /// run of a turn that works or stops. A run a running subagent holds
    /// live elsewhere does not (`agents-subagent-spawn-line` review S1).
    pub turn: bool,
}

impl StepRun {
    /// Drawn as a group: two or more lines, or any live run with a line
    /// (decided, user, 2026-12-08: a finished run of one is drawn bare).
    pub fn grouped(&self) -> bool {
        self.drawn.len() >= 2 || (self.state.live() && !self.drawn.is_empty())
    }
}

/// A tool call's file changes' lines added and removed.
fn changed_lines(entry: &Entry) -> (usize, usize) {
    tool::diff_counts(entry).unwrap_or((0, 0))
}

/// Whether a tool call failed, as its line shows it: a failed status, or
/// a command that ended failed ([`tool::trace_status`]'s test).
fn failed(entry: &Entry) -> bool {
    match entry {
        Entry::Tool { status: ToolStatus::Failed, .. } => true,
        Entry::Tool { .. } => tool::last_exit_failed(entry),
        Entry::User { .. }
        | Entry::Agent { .. }
        | Entry::Thought { .. }
        | Entry::Relayed { .. }
        | Entry::Permission { .. }
        | Entry::Question { .. }
        | Entry::Notice { .. }
        | Entry::Failure(_) | Entry::Sent { .. } | Entry::Subagent { .. } | Entry::SubagentMessage { .. }
        | Entry::Compaction { .. } => false,
    }
}

/// The commentary messages of `entries` that are steps (OpenSpec change
/// `agents-air-codex`, decision 4), in one pass from the end. A commentary
/// is a step when a later agent message of its turn has another phase or
/// none (the answer came), or, in the newest turn while it works or stops
/// (`live`), when nothing but steps, other commentary and `skipped`
/// entries follows it. Otherwise (a turn stopped, failed or ended on
/// commentary) it isn't, and is drawn as a message. A turn ends at the next
/// turn's prompt.
pub(super) fn commentary_steps(
    entries: &[(EntryId, Entry)],
    live: Live,
    skipped: impl Fn(EntryId, &Entry) -> bool,
) -> BTreeSet<EntryId> {
    let working = match live {
        Live::Working | Live::Stopping => true,
        Live::Over => false,
    };
    let mut steps = BTreeSet::new();
    // Of the entries after the one at hand, in its turn: an answer came;
    // something that isn't a step came; the turn is the newest.
    let (mut answered, mut cut, mut newest) = (false, false, true);
    for (id, entry) in entries.iter().rev() {
        match entry {
            Entry::User { steered: false, .. } => (answered, cut, newest) = (false, false, false),
            // Given to the turn, which goes on (OpenSpec change
            // `agents-prompt-ghost-text-send-now`, decision 9).
            Entry::User { steered: true, .. } => {}
            Entry::Agent { phase: Some(MessagePhase::Commentary), .. } => {
                if answered || (working && newest && !cut) {
                    steps.insert(*id);
                }
            }
            Entry::Agent { phase: Some(MessagePhase::FinalAnswer) | None, .. } => (answered, cut) = (true, true),
            // A question is a step, as a permission request is
            // (`agents-form-elicitation`, decision 9).
            Entry::Tool { .. }
            | Entry::Permission { .. }
            | Entry::Question { .. }
            | Entry::Thought { .. }
            | Entry::Relayed { .. }
            // A subagent's lines cut nothing (`agents-subagent-spawn-line`).
            | Entry::Subagent { .. }
            | Entry::SubagentMessage { .. } => {}
            Entry::Notice { .. } | Entry::Failure(_) | Entry::Sent { .. } | Entry::Compaction { .. } => cut |= !skipped(*id, entry),
        }
    }
    steps
}

/// Whether commentary `id` of `entries` is a step ([`commentary_steps`],
/// nothing skipped).
#[cfg(test)]
fn commentary_is_step(entries: &[(EntryId, Entry)], id: EntryId, live: Live) -> bool {
    commentary_steps(entries, live, |_, _| false).contains(&id)
}

/// The runs of `entries` (decision 1), each entry's [`Role`] as `role`
/// says: consecutive steps, cut by any other entry. The newest run is live
/// when nothing but skipped entries follows it and `live` says the turn
/// works; every other run is over, unless one of its members started a
/// subagent that still runs (`child_runs`; OpenSpec change
/// `agents-air-background-work`, decision 6), which keeps it live. A member
/// that `messaged` says is a call drawn as a Messaged line (`agents-subagent-
/// spawn-line`, decision 6a) counts as one step and never as a failed one.
pub(super) fn step_runs(
    entries: &[(EntryId, Entry)],
    role: impl Fn(EntryId, &Entry) -> Role,
    live: Live,
    child_runs: impl Fn(EntryId) -> bool,
    messaged: impl Fn(EntryId) -> bool,
) -> Vec<StepRun> {
    let mut runs = Vec::new();
    let mut open: Option<StepRun> = None;
    for (id, entry) in entries {
        match role(*id, entry) {
            Role::Skip => {}
            Role::Cut => runs.extend(open.take()),
            Role::Step { drawn, pending } => {
                let run = open.get_or_insert_with(|| StepRun {
                    key: *id,
                    members: Vec::new(),
                    drawn: Vec::new(),
                    pending: None,
                    state: RunState::Done { steps: 0, failed: 0, added: 0, removed: 0 },
                    turn: false,
                });
                run.members.push(*id);
                if drawn {
                    run.drawn.push(*id);
                }
                run.pending = pending.or(run.pending);
            }
        }
    }
    let newest = open.take();
    let at = runs.len();
    runs.extend(newest);
    for (index, run) in runs.iter_mut().enumerate() {
        let newest = index == at;
        run.turn = newest && live != Live::Over;
        let child = run.members.iter().any(|id| child_runs(*id));
        run.state = match (newest, live, run.pending) {
            (true, Live::Working | Live::Stopping, Some(ask)) => RunState::Waiting(ask),
            (true, Live::Working, None) => RunState::Live,
            (true, Live::Stopping, None) => RunState::Stopping,
            (true, Live::Over, _) | (false, _, _) if child => RunState::Live,
            (true, Live::Over, _) | (false, _, _) => {
                let tools = run
                    .members
                    .iter()
                    .filter_map(|id| Some((*id, entries.binary_search_by_key(id, |(own, _)| *own).ok()?)))
                    .map(|(id, index)| (id, &entries[index].1));
                let (mut failures, mut added, mut removed) = (0, 0, 0);
                for (id, entry) in tools {
                    failures += usize::from(failed(entry) && !messaged(id));
                    let (a, r) = changed_lines(entry);
                    added += a;
                    removed += r;
                }
                RunState::Done { steps: run.drawn.len(), failed: failures, added, removed }
            }
        };
    }
    runs
}

/// How a run's summary line is drawn: running (a spinner and shimmer),
/// waiting on a request, done, or done with a failure (destructive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryTone {
    Running,
    Waiting,
    Done,
    Failed,
}

/// A run's summary line (decisions 3 and 4): the working row's words while
/// live (`Working…`, `Stopping…`, `Waiting for approval`, or `Waiting for
/// an answer` when its newest pending ask is a question); once over `Took N
/// steps`, `, M failed` after it when M of its tool calls failed, with its
/// file changes' `+a −r` as the description when there are any.
pub(in crate::agent::model) fn summary(state: RunState) -> (String, Option<String>, SummaryTone) {
    match state {
        RunState::Live => ("Working\u{2026}".into(), None, SummaryTone::Running),
        RunState::Stopping => ("Stopping\u{2026}".into(), None, SummaryTone::Running),
        RunState::Waiting(Ask::Permission) => ("Waiting for approval".into(), None, SummaryTone::Waiting),
        RunState::Waiting(Ask::Question) => ("Waiting for an answer".into(), None, SummaryTone::Waiting),
        RunState::Done { steps, failed, added, removed } => {
            let mut title = format!("Took {steps} {}", if steps == 1 { "step" } else { "steps" });
            if failed > 0 {
                title.push_str(&format!(", {failed} failed"));
            }
            let description = (added > 0 || removed > 0).then(|| format!("+{added} \u{2212}{removed}"));
            (title, description, if failed > 0 { SummaryTone::Failed } else { SummaryTone::Done })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::{DiffLine, Exit, FileChange, FileOp, Hunk, Output, ToolItem, ToolKind};

    fn tool(status: ToolStatus) -> Entry {
        Entry::tool("c".into(), "Read main.rs".into(), ToolKind::Read, status)
    }

    fn with(entry: Entry, items: Vec<ToolItem>) -> Entry {
        match entry {
            Entry::Tool { call, title, kind, status, more, locations, input, result, hint, backgrounded, .. } => {
                Entry::Tool { call, title, kind, status, content: items, more, locations, input, result, hint, backgrounded }
            }
            other => other,
        }
    }

    fn exit(code: i32) -> ToolItem {
        ToolItem::Output(Output { exit: Some(Exit::Code { code }), ..Output::default() })
    }

    fn diff(added: usize, removed: usize) -> ToolItem {
        let mut lines: Vec<DiffLine> = (0..added).map(|_| DiffLine::Added("a".into())).collect();
        lines.extend((0..removed).map(|_| DiffLine::Removed("r".into())));
        ToolItem::Diff(FileChange {
            op: FileOp::Modify,
            path: "main.rs".into(),
            hunks: vec![Hunk { old_start: 1, new_start: 1, lines }],
            omitted: 0,
        })
    }

    fn log(entries: Vec<Entry>) -> Vec<(EntryId, Entry)> {
        entries.into_iter().enumerate().map(|(i, entry)| (EntryId(i as u64 + 1), entry)).collect()
    }

    /// Each entry's role as the zone gives it with nothing hidden: a
    /// pending request a step of its own, the rest by kind.
    fn plain(_: EntryId, entry: &Entry) -> Role {
        match entry {
            Entry::Tool { .. } | Entry::Thought { .. } | Entry::Relayed { .. } => Role::Step { drawn: true, pending: None },
            Entry::Permission { outcome, .. } => {
                Role::Step { drawn: true, pending: outcome.is_none().then_some(Ask::Permission) }
            }
            Entry::Question { outcome, .. } => Role::Step { drawn: true, pending: outcome.is_none().then_some(Ask::Question) },
            Entry::Subagent { .. } | Entry::SubagentMessage { .. } => Role::Skip,
            Entry::User { .. }
            | Entry::Agent { .. }
            | Entry::Notice { .. }
            | Entry::Failure(_) | Entry::Sent { .. }
            | Entry::Compaction { .. } => Role::Cut,
        }
    }

    /// No member started a subagent that still runs.
    fn idle(_: EntryId) -> bool {
        false
    }

    /// `agents-air-background-work` 5.3: a group whose turn is over, or
    /// that text after it closed, stays live while a member's subagent
    /// runs; a waiting request still names the live one.
    #[test]
    fn a_group_with_a_running_subagent_stays_live() {
        let entries = log(vec![user("go"), tool(ToolStatus::Completed), tool(ToolStatus::Completed), agent("Started")]);
        let child = |id: EntryId| id == EntryId(3);
        let runs = step_runs(&entries, plain, Live::Over, child, idle);
        assert_eq!(runs[0].state, RunState::Live, "the turn ended, the subagent runs");
        assert!(runs[0].grouped());
        let runs = step_runs(&entries, plain, Live::Working, child, idle);
        assert_eq!(runs[0].state, RunState::Live, "text after it, the subagent runs");
        assert!(matches!(step_runs(&entries, plain, Live::Over, idle, idle)[0].state, RunState::Done { steps: 2, .. }));
        let request = Entry::Permission { call: None, title: "Run?".into(), description: None, asks: None, options: Vec::new(), outcome: None };
        let entries = log(vec![tool(ToolStatus::Completed), request]);
        let runs = step_runs(&entries, plain, Live::Working, |id| id == EntryId(1), idle);
        assert_eq!(runs[0].state, RunState::Waiting(Ask::Permission));
    }

    /// As [`plain`], with a subagent's start line and a Messaged line steps
    /// of their own (`agents-subagent-spawn-line`, decision 8).
    fn lines(id: EntryId, entry: &Entry) -> Role {
        match entry {
            Entry::Subagent { .. } | Entry::SubagentMessage { .. } => Role::Step { drawn: true, pending: None },
            _ => plain(id, entry),
        }
    }

    fn spawn() -> Entry {
        Entry::Subagent { thread: crate::agent::transcript::ThreadId(1) }
    }

    fn messaged(task: &str) -> Entry {
        Entry::SubagentMessage { thread: crate::agent::transcript::ThreadId(1), name: "lister".into(), task: Some(task.into()), call: None }
    }

    /// `agents-subagent-spawn-line` 3.2 (decision 8): B3's order, a line and
    /// a call, is one group; B5's two lines are `Took 2 steps`; a group
    /// holding a running subagent's line stays live past its turn and is
    /// done when the subagent ends; a failed subagent is never a failed
    /// step.
    #[test]
    fn a_start_line_is_one_step_and_keeps_its_group_live_while_the_subagent_runs() {
        let entries = log(vec![user("go"), spawn(), tool(ToolStatus::Completed), agent("Done")]);
        let runs = step_runs(&entries, lines, Live::Over, idle, idle);
        assert_eq!(members(&runs), [vec![2, 3]]);
        assert!(matches!(runs[0].state, RunState::Done { steps: 2, failed: 0, .. }));
        let runs = step_runs(&entries, lines, Live::Over, |id| id == EntryId(2), idle);
        assert_eq!(runs[0].state, RunState::Live, "the subagent runs after its turn ended");
        assert!(runs[0].grouped());
        let runs = step_runs(&entries, lines, Live::Over, idle, idle);
        assert!(matches!(runs[0].state, RunState::Done { steps: 2, .. }), "the subagent ended");
        // Two started in one message, then the answer.
        let entries = log(vec![user("go"), spawn(), spawn(), agent("Both")]);
        let runs = step_runs(&entries, lines, Live::Over, idle, idle);
        assert_eq!(summary(runs[0].state).0, "Took 2 steps");
    }

    /// A Messaged line is a step that never keeps a group live: its group is
    /// its turn's, and it is counted once.
    #[test]
    fn a_messaged_line_is_one_step_and_never_keeps_a_group_live() {
        let entries = log(vec![user("go"), messaged("Now count them"), tool(ToolStatus::Completed)]);
        let runs = step_runs(&entries, lines, Live::Over, idle, idle);
        assert_eq!(summary(runs[0].state).0, "Took 2 steps");
        assert!(!runs[0].state.live());
        let runs = step_runs(&entries, lines, Live::Working, idle, idle);
        assert_eq!(runs[0].state, RunState::Live, "its turn still works");
    }

    /// A call drawn as a Messaged line is a step but never a failed one,
    /// whatever its status (decision 6a); another failed call still is.
    #[test]
    fn a_call_drawn_as_a_messaged_line_is_never_failed() {
        let entries = log(vec![tool(ToolStatus::Failed), tool(ToolStatus::Failed)]);
        let runs = step_runs(&entries, lines, Live::Over, idle, |id| id == EntryId(1));
        assert_eq!(summary(runs[0].state), ("Took 2 steps, 1 failed".into(), None, SummaryTone::Failed));
        let runs = step_runs(&entries, lines, Live::Over, idle, |_| true);
        assert_eq!(summary(runs[0].state), ("Took 2 steps".into(), None, SummaryTone::Done));
    }

    fn members(runs: &[StepRun]) -> Vec<Vec<u64>> {
        runs.iter().map(|run| run.members.iter().map(|id| id.0).collect()).collect()
    }

    fn notice(text: &str) -> Entry {
        use crate::agent::transcript::{NoticeLevel, NoticeWeight};
        Entry::Notice { level: NoticeLevel::Info, weight: NoticeWeight::Normal, text: text.into() }
    }

    fn user(text: &str) -> Entry {
        Entry::user(text)
    }

    fn agent(text: &str) -> Entry {
        Entry::agent(text)
    }

    fn thought() -> Entry {
        Entry::Thought { text: "hmm".into() }
    }

    /// Task 1.1: a run is cut by an agent message, a notice and a user
    /// message; text between steps gives two runs.
    #[test]
    fn runs_are_cut_by_other_entries() {
        let entries = log(vec![
            user("go"),
            tool(ToolStatus::Completed),
            tool(ToolStatus::Completed),
            agent("Found it."),
            tool(ToolStatus::Completed),
            notice("note"),
            thought(),
            tool(ToolStatus::Completed),
            user("again"),
            tool(ToolStatus::Completed),
        ]);
        let runs = step_runs(&entries, plain, Live::Over, idle, idle);
        assert_eq!(members(&runs), [vec![2, 3], vec![5], vec![7, 8], vec![10]]);
        assert_eq!(runs[0].key, EntryId(2));
        assert!(runs[0].grouped());
        assert!(!runs[1].grouped(), "a done run of one is drawn bare");
        assert!(!runs[3].grouped());
    }

    /// A notice the transcript level hides doesn't cut a run.
    #[test]
    fn a_hidden_notice_doesnt_cut_a_run() {
        let entries = log(vec![tool(ToolStatus::Completed), notice("note"), tool(ToolStatus::Completed)]);
        let role = |id: EntryId, entry: &Entry| if id == EntryId(2) { Role::Skip } else { plain(id, entry) };
        assert_eq!(members(&step_runs(&entries, role, Live::Over, idle, idle)), [vec![1, 3]]);
    }

    /// Task 1.1: the newest run of a working turn is live, grouped even
    /// alone; a run the turn's end leaves is done; one with text after it
    /// is done while the turn works.
    #[test]
    fn the_newest_run_of_a_working_turn_is_live() {
        let entries = log(vec![user("go"), tool(ToolStatus::InProgress)]);
        let runs = step_runs(&entries, plain, Live::Working, idle, idle);
        assert_eq!(runs[0].state, RunState::Live);
        assert!(runs[0].grouped(), "a live run of one is grouped");
        let runs = step_runs(&entries, plain, Live::Over, idle, idle);
        assert!(matches!(runs[0].state, RunState::Done { steps: 1, .. }));
        assert!(!runs[0].grouped());
        let entries = log(vec![user("go"), tool(ToolStatus::Completed), tool(ToolStatus::Completed), agent("All")]);
        let runs = step_runs(&entries, plain, Live::Working, idle, idle);
        assert!(matches!(runs[0].state, RunState::Done { steps: 2, .. }), "the reply streams");
        // A skipped entry after the newest run leaves it live.
        let entries = log(vec![tool(ToolStatus::Completed), notice("hidden")]);
        let role = |id: EntryId, entry: &Entry| if id == EntryId(2) { Role::Skip } else { plain(id, entry) };
        assert_eq!(step_runs(&entries, role, Live::Working, idle, idle)[0].state, RunState::Live);
    }

    /// Task 1.1: a pending request makes the live run `Waiting`, a cancel
    /// `Stopping`.
    #[test]
    fn a_pending_request_waits_and_a_cancel_stops() {
        let request = Entry::Permission { call: None, title: "Run?".into(), description: None, asks: None, options: Vec::new(), outcome: None };
        let entries = log(vec![tool(ToolStatus::InProgress), request]);
        let runs = step_runs(&entries, plain, Live::Working, idle, idle);
        assert_eq!(runs[0].state, RunState::Waiting(Ask::Permission));
        assert_eq!(runs[0].pending, Some(Ask::Permission));
        let entries = log(vec![tool(ToolStatus::InProgress)]);
        assert_eq!(step_runs(&entries, plain, Live::Stopping, idle, idle)[0].state, RunState::Stopping);
    }

    /// `agents-form-elicitation` 4.3: a question is a step, cutting no run;
    /// a waiting one makes the live run `Waiting` and holds its group open
    /// (`pending`), even once the turn is over; an answered one doesn't.
    #[test]
    fn a_question_is_a_step_and_a_waiting_one_holds_its_group() {
        use crate::agent::transcript::{Form, QuestionOutcome};
        let question = |outcome: Option<QuestionOutcome>| Entry::Question {
            call: None,
            message: "Which?".into(),
            form: Form { title: None, description: None, fields: Vec::new() },
            outcome,
        };
        let entries = log(vec![user("go"), tool(ToolStatus::Completed), question(None), tool(ToolStatus::InProgress)]);
        let runs = step_runs(&entries, plain, Live::Working, idle, idle);
        assert_eq!(members(&runs), [vec![2, 3, 4]], "no cut");
        assert_eq!(runs[0].state, RunState::Waiting(Ask::Question));
        assert_eq!(runs[0].pending, Some(Ask::Question));
        let runs = step_runs(&entries, plain, Live::Over, idle, idle);
        assert!(runs[0].pending.is_some(), "held open past the turn");
        assert!(matches!(runs[0].state, RunState::Done { steps: 3, .. }));
        let entries = log(vec![tool(ToolStatus::Completed), question(Some(QuestionOutcome::Skipped))]);
        let runs = step_runs(&entries, plain, Live::Over, idle, idle);
        assert_eq!(members(&runs), [vec![1, 2]]);
        assert_eq!(runs[0].pending, None);
    }

    /// A group waiting on a question titles itself `Waiting for an answer`,
    /// one waiting on a permission `Waiting for approval`; with both, the
    /// newest pending ask names it.
    #[test]
    fn a_group_waiting_on_a_question_waits_for_an_answer() {
        use crate::agent::transcript::Form;
        let question =
            Entry::Question { call: None, message: "Which?".into(), form: Form { title: None, description: None, fields: Vec::new() }, outcome: None };
        let request = Entry::Permission { call: None, title: "Run?".into(), description: None, asks: None, options: Vec::new(), outcome: None };
        let entries = log(vec![tool(ToolStatus::Completed), question.clone()]);
        let runs = step_runs(&entries, plain, Live::Working, idle, idle);
        assert_eq!(summary(runs[0].state).0, "Waiting for an answer");
        let entries = log(vec![question.clone(), request.clone()]);
        assert_eq!(summary(step_runs(&entries, plain, Live::Working, idle, idle)[0].state).0, "Waiting for approval", "the newest ask");
        let entries = log(vec![request, question]);
        assert_eq!(summary(step_runs(&entries, plain, Live::Working, idle, idle)[0].state).0, "Waiting for an answer", "the newest ask");
    }

    /// A step with no line of its own (a call a pending request stands in
    /// for) is a member but no drawn step.
    #[test]
    fn a_step_with_no_line_isnt_counted() {
        let entries = log(vec![tool(ToolStatus::Completed), tool(ToolStatus::Completed), agent("ok")]);
        let role = |id: EntryId, entry: &Entry| match id {
            EntryId(1) => Role::Step { drawn: false, pending: None },
            _ => plain(id, entry),
        };
        let runs = step_runs(&entries, role, Live::Over, idle, idle);
        assert_eq!(runs[0].members.len(), 2);
        assert_eq!(runs[0].drawn, [EntryId(2)]);
        assert!(!runs[0].grouped());
        assert!(matches!(runs[0].state, RunState::Done { steps: 1, .. }));
    }

    fn commentary(text: &str) -> Entry {
        Entry::agent_in(text, Some(MessagePhase::Commentary))
    }

    fn answer(text: &str) -> Entry {
        Entry::agent_in(text, Some(MessagePhase::FinalAnswer))
    }

    /// `agents-air-codex` 3.1: while its turn works, a commentary with
    /// only steps and other commentary after it is a step; text that isn't
    /// a step after it, or an earlier turn, makes it a message.
    #[test]
    fn commentary_is_a_step_while_its_turn_works() {
        let entries = log(vec![user("go"), commentary("Looking."), tool(ToolStatus::InProgress), commentary("Now the test.")]);
        for live in [Live::Working, Live::Stopping] {
            assert!(commentary_is_step(&entries, EntryId(2), live));
            assert!(commentary_is_step(&entries, EntryId(4), live), "the newest, streaming");
        }
        let entries = log(vec![user("go"), commentary("Looking."), notice("note"), tool(ToolStatus::InProgress)]);
        assert!(!commentary_is_step(&entries, EntryId(2), Live::Working), "a notice after it");
        assert!(commentary_steps(&entries, Live::Working, |id, _| id == EntryId(3)).contains(&EntryId(2)), "a hidden one");
        // A next user entry ends its turn, unanswered.
        let entries = log(vec![user("go"), commentary("Looking."), user("again"), tool(ToolStatus::InProgress)]);
        assert!(!commentary_is_step(&entries, EntryId(2), Live::Working));
    }

    /// `agents-air-codex` 3.1: once over, a commentary is a step when an
    /// answer (a final answer, or a message with no phase) came after it in
    /// its turn, else a message: a turn ended on commentary, or two
    /// commentaries and no answer.
    #[test]
    fn commentary_is_a_step_once_its_turn_answered() {
        let entries = log(vec![user("go"), commentary("Looking."), tool(ToolStatus::Completed), answer("Done.")]);
        assert!(commentary_is_step(&entries, EntryId(2), Live::Over));
        assert!(commentary_is_step(&entries, EntryId(2), Live::Working), "the answer streaming");
        let entries = log(vec![user("go"), commentary("Looking."), tool(ToolStatus::Completed), agent("Done.")]);
        assert!(commentary_is_step(&entries, EntryId(2), Live::Over), "an unphased message answers too");
        let entries = log(vec![user("go"), commentary("Looking."), tool(ToolStatus::Completed)]);
        assert!(!commentary_is_step(&entries, EntryId(2), Live::Over), "a turn ended on commentary");
        let entries = log(vec![user("go"), commentary("One."), tool(ToolStatus::Completed), commentary("Two.")]);
        assert!(!commentary_is_step(&entries, EntryId(2), Live::Over));
        assert!(!commentary_is_step(&entries, EntryId(4), Live::Over));
        // A later turn's answer doesn't answer an earlier turn.
        let entries = log(vec![user("go"), commentary("Looking."), user("again"), answer("Done.")]);
        assert!(!commentary_is_step(&entries, EntryId(2), Live::Over));
        // An answer is never a step.
        let entries = log(vec![user("go"), commentary("Looking."), answer("Done.")]);
        assert_eq!(commentary_steps(&entries, Live::Over, |_, _| false), BTreeSet::from([EntryId(2)]));
    }

    /// `agents-prompt-ghost-text-send-now`, decision 9: a message given to
    /// a running turn doesn't end it, so the commentary before it is
    /// answered by what follows.
    #[test]
    fn a_message_given_to_the_turn_doesnt_end_it_for_commentary() {
        let mut entries = vec![user("go"), commentary("Looking."), tool(ToolStatus::InProgress), Entry::steered("and the docs")];
        assert!(commentary_is_step(&log(entries.clone()), EntryId(2), Live::Working), "as before the message came");
        assert!(!commentary_is_step(&log(entries.clone()), EntryId(2), Live::Over), "a turn ended on commentary");
        entries.push(answer("Done."));
        assert!(commentary_is_step(&log(entries), EntryId(2), Live::Over), "the turn's answer");
    }

    /// Task 1.2: the words with no failure, a failed status, a failed
    /// exit, and file changes summed across two calls.
    #[test]
    fn the_summary_words() {
        let done = |entries: Vec<Entry>| step_runs(&log(entries), plain, Live::Over, idle, idle)[0].state;
        let state = done(vec![tool(ToolStatus::Completed), tool(ToolStatus::Completed)]);
        assert_eq!(summary(state), ("Took 2 steps".into(), None, SummaryTone::Done));
        let state = done(vec![tool(ToolStatus::Completed), tool(ToolStatus::Failed), tool(ToolStatus::Completed)]);
        assert_eq!(summary(state), ("Took 3 steps, 1 failed".into(), None, SummaryTone::Failed));
        let state = done(vec![
            tool(ToolStatus::Completed),
            with(tool(ToolStatus::Completed), vec![exit(1)]),
            with(tool(ToolStatus::Completed), vec![exit(0)]),
        ]);
        assert_eq!(summary(state), ("Took 3 steps, 1 failed".into(), None, SummaryTone::Failed));
        let state = done(vec![
            with(tool(ToolStatus::Completed), vec![diff(12, 3)]),
            with(tool(ToolStatus::Completed), vec![diff(4, 1)]),
        ]);
        assert_eq!(summary(state), ("Took 2 steps".into(), Some("+16 \u{2212}4".into()), SummaryTone::Done));
        assert_eq!(summary(RunState::Live).0, "Working\u{2026}");
        assert_eq!(summary(RunState::Stopping).0, "Stopping\u{2026}");
        assert_eq!(summary(RunState::Waiting(Ask::Permission)), ("Waiting for approval".into(), None, SummaryTone::Waiting));
        assert_eq!(summary(RunState::Waiting(Ask::Question)), ("Waiting for an answer".into(), None, SummaryTone::Waiting));
    }
}
