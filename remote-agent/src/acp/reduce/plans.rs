//! The agent's plans (OpenSpec change `agents-plans`, decisions 3, 4, 11
//! and 12): kept in the log by id as session state, not entries, each
//! bounded and cleaned here before its [`Event::Plan`], and never cleared
//! by Brindle on its own. A plan goes when the agent removes it, when a
//! client dismisses it, or when the session opens a new ACP session. A
//! dismissed plan's record (`AgentSession::dismissed`) keeps an unchanged
//! resend away; one that differs brings it back. Pure, as the rest of the
//! reducer.

use std::collections::VecDeque;

use brindle_transcript::{
    Event, ItemStatus, MAX_PATH, MAX_PLAN_ITEMS, NoticeLevel, NoticeWeight, PLAN_ITEM_TEXT, PLAN_TEXT,
    PLANS_LIMIT, Plan, PlanBody, PlanItem, Priority, Thread, ThreadId, ToolStatus, chunks, clean,
};

use crate::acp::forms::{Patch, PlanChange, Update};
use crate::acp::limits::{CHILD_PLANS_LIMIT, MAX_PLAN_FILES, MAX_PLAN_ID, MAX_PLAN_NAME, MAX_UNPLACED_PLANS};

use super::terminals::absolute;
use super::text::{bound, cut_at};
use super::{Moment, Phase, Refused, Replay, ReplayEnd, Step};

impl Step<'_> {
    /// A plan the agent sent or removed.
    pub(super) fn plan_change(&mut self, change: PlanChange) {
        match change {
            PlanChange::Set { plan, unreadable } => {
                // An ACP plan wins over the steps (`agents-antigravity-steps`).
                if plan.id != STEPS_PLAN {
                    self.agent_removed_plan(STEPS_PLAN);
                }
                self.agent_plan(plan, unreadable);
            }
            PlanChange::Append { id, text } => self.agent_appended(id, &text),
            PlanChange::Removed { id } => self.agent_removed_plan(&id),
            PlanChange::Unreadable { what } => {
                if !self.muted() {
                    self.notice(
                        NoticeLevel::Warning, NoticeWeight::Normal,
                        format!("the agent sent a plan Brindle can't read: {what}"),
                    );
                }
            }
        }
    }

    /// The plan `sent` as the agent sent it, `unreadable` of its entries
    /// left out: bounded and cleaned, then nothing when it equals the plan
    /// held under its id or the one dismissed there; refused when it would
    /// take the session's plans past [`PLANS_LIMIT`]; else kept, dropping
    /// the dismissed record. Its notices are written only when it is kept
    /// (decision 12), and never during a muted replay.
    fn agent_plan(&mut self, sent: Plan, unreadable: usize) {
        if sent.id.len() > MAX_PLAN_ID || sent.id.chars().any(char::is_control) {
            if !self.muted() {
                self.notice(
                    NoticeLevel::Warning, NoticeWeight::Normal,
                    "the agent sent a plan Brindle can't read: its id is too long or holds a control character".into(),
                );
            }
            return;
        }
        let (mut plan, sent_items) = bounded(sent);
        // A plan-mode plan with no path takes its ExitPlanMode call's
        // (`agents-air-background-work`, decision 11).
        if let PlanBody::Markdown { path: path @ None, .. } = &mut plan.body
            && let Some(call) = plan.id.strip_prefix(PLAN_MODE)
        {
            *path = plan_file(&self.s.plan_files, call).map(str::to_owned);
        }
        let held = self.s.transcript.plan(&plan.id);
        if held == Some(&plan) || self.s.dismissed.get(&plan.id) == Some(&plan) {
            return;
        }
        let others: usize = self
            .s
            .transcript
            .plans()
            .iter()
            .chain(self.s.dismissed.values())
            .filter(|other| other.id != plan.id)
            .map(plan_len)
            .sum();
        if others.saturating_add(plan_len(&plan)) > PLANS_LIMIT {
            if !self.muted() {
                self.notice(
                    NoticeLevel::Warning, NoticeWeight::Normal,
                    format!(
                        "the agent's plan wasn't kept: the session's plans are at their limit of {} MiB",
                        PLANS_LIMIT / (1024 * 1024)
                    ),
                );
            }
            return;
        }
        self.s.dismissed.remove(&plan.id);
        self.s.unplaced.remove(&plan.id);
        let kept = match &plan.body {
            PlanBody::Items { items, .. } => Some(items.len()),
            PlanBody::Markdown { .. } => None,
        };
        let cut = matches!(plan.body, PlanBody::Markdown { cut: true, .. });
        self.emit(Event::Plan { plan });
        if self.muted() {
            return;
        }
        let mut said = Vec::new();
        if let (Some(sent), Some(kept)) = (sent_items, kept)
            && sent > kept
        {
            said.push(format!("it has {sent} items, and the first {kept} are kept"));
        }
        if unreadable > 0 {
            let items = if unreadable == 1 { "item" } else { "items" };
            said.push(format!("{unreadable} {items} couldn't be read"));
        }
        if cut {
            said.push(format!("its text is cut at {} KiB", PLAN_TEXT / 1024));
        }
        if !said.is_empty() {
            self.notice(NoticeLevel::Warning, NoticeWeight::Normal, format!("the agent's plan: {}", said.join("; ")));
        }
    }

    /// Text the agent appended to its Markdown plan `id` (OpenSpec change
    /// `agents-air-codex`, decision 6), cleaned as plan text is:
    /// - to a held Markdown plan: kept up to [`PLAN_TEXT`], the rest dropped
    ///   and the plan marked `cut` (appends after a cut add nothing), and
    ///   sent as [`Event::PlanAppended`] in [`TEXT_CHUNK`] pieces. One that
    ///   would take the session's plans past [`PLANS_LIMIT`] isn't kept: the
    ///   plan is marked cut when that fits, so the notice is said once;
    /// - to a dismissed Markdown plan: appended to its record, which then
    ///   differs, so the plan comes back whole ([`Step::agent_plan`]);
    /// - anywhere else (no such plan, or a checklist): nothing is kept, and
    ///   a warning notice says so, once per id until a whole plan of that
    ///   id is kept or removed (`AgentSession::unplaced`).
    ///
    /// Applied during a muted replay as any plan is; its notices aren't
    /// written then.
    fn agent_appended(&mut self, id: String, text: &str) {
        let held = match self.s.transcript.plan(&id).map(|plan| &plan.body) {
            Some(PlanBody::Markdown { text: held, path, cut }) => Some((held.clone(), path.clone(), *cut)),
            Some(PlanBody::Items { .. }) | None => None,
        };
        let Some((held, path, cut)) = held else {
            return match self.s.dismissed.get(&id).map(|plan| &plan.body) {
                Some(PlanBody::Markdown { text: before, path, cut }) => {
                    let grown = Plan {
                        id: id.clone(),
                        body: PlanBody::Markdown {
                            text: format!("{before}{}", cleaned_within(text, PLAN_TEXT).0),
                            path: path.clone(),
                            cut: *cut,
                        },
                    };
                    self.agent_plan(grown, 0);
                }
                Some(PlanBody::Items { .. }) | None => {
                    // Said once per id (decision 6), not once per delta.
                    if !self.muted() && !self.s.unplaced.contains(&id) {
                        self.notice(
                            NoticeLevel::Warning, NoticeWeight::Normal,
                            "the agent sent plan text Brindle couldn't place: it has no such Markdown plan".into(),
                        );
                        if id.len() <= MAX_PLAN_ID && self.s.unplaced.len() < MAX_UNPLACED_PLANS {
                            self.s.unplaced.insert(id);
                        }
                    }
                }
            };
        };
        if cut {
            return;
        }
        let (kept, was_cut) = cleaned_within(text, PLAN_TEXT.saturating_sub(held.len()));
        if kept.is_empty() && !was_cut {
            return;
        }
        let others: usize = self
            .s
            .transcript
            .plans()
            .iter()
            .chain(self.s.dismissed.values())
            .filter(|other| other.id != id)
            .map(plan_len)
            .sum();
        let grown = |text: String, cut: bool| Plan {
            id: id.clone(),
            body: PlanBody::Markdown { text, path: path.clone(), cut },
        };
        if others.saturating_add(plan_len(&grown(format!("{held}{kept}"), was_cut))) > PLANS_LIMIT {
            if !self.muted() {
                self.notice(
                    NoticeLevel::Warning, NoticeWeight::Normal,
                    format!(
                        "the agent's plan text wasn't kept: the session's plans are at their limit of {} MiB",
                        PLANS_LIMIT / (1024 * 1024)
                    ),
                );
            }
            // Marked cut when that fits, so the appends after it add
            // nothing and the notice isn't said again.
            if others.saturating_add(plan_len(&grown(held, true))) <= PLANS_LIMIT {
                self.emit(Event::PlanAppended { id, text: String::new(), cut: true });
            }
            return;
        }
        let pieces: Vec<&str> = chunks(&kept).collect();
        let last = pieces.len().saturating_sub(1);
        for (at, piece) in pieces.into_iter().enumerate() {
            self.emit(Event::PlanAppended {
                id: id.clone(),
                text: piece.to_owned(),
                cut: was_cut && at == last,
            });
        }
        if was_cut && !self.muted() {
            self.notice(
                NoticeLevel::Warning, NoticeWeight::Normal,
                format!("the agent's plan: its text is cut at {} KiB", PLAN_TEXT / 1024),
            );
        }
    }

    /// The agent removed plan `id` (v1's `plan` with no entries removes
    /// the unnamed one): its `PlanRemoved` when the session holds it, and
    /// its dismissed record goes either way. One the session doesn't hold
    /// changes nothing else, as ACP asks.
    fn agent_removed_plan(&mut self, id: &str) {
        self.s.dismissed.remove(id);
        self.s.unplaced.remove(id);
        if self.s.transcript.plan(id).is_some() {
            self.emit(Event::PlanRemoved { id: id.to_owned() });
        }
    }

    /// `AGENT_DISMISS_PLAN` (decision 4): plan `plan`, or every plan the
    /// session holds, removed and recorded as dismissed, whatever the
    /// agent's state; the agent isn't told. A dismissal is the user's, so
    /// it is checkpointed at once (decision 12).
    pub(super) fn dismiss_plan(&mut self, plan: Option<String>) -> Result<(), Refused> {
        let plans: Vec<Plan> = match &plan {
            Some(id) => self.s.transcript.plan(id).cloned().into_iter().collect(),
            None => self.s.transcript.plans().to_vec(),
        };
        if plans.is_empty() {
            return Err(Refused::NoSuchPlan { id: plan });
        }
        for plan in plans {
            let id = plan.id.clone();
            self.s.dismissed.insert(id.clone(), plan);
            self.emit(Event::PlanRemoved { id });
        }
        self.mark(Moment::Dismissed);
        Ok(())
    }

    /// The session opened another ACP session than the log's conversation
    /// (decisions 11 and 12): its plans and dismissed records are the old
    /// conversation's, so every plan goes, a `PlanRemoved` each.
    pub(super) fn drop_plans(&mut self) {
        self.s.dismissed.clear();
        self.s.unplaced.clear();
        let ids: Vec<String> = self.s.transcript.plans().iter().map(|plan| plan.id.clone()).collect();
        for id in ids {
            self.emit(Event::PlanRemoved { id });
        }
    }

    /// A plan subagent `thread` sent or removed (a subagent's TodoWrite;
    /// OpenSpec change `agents-air-background-work`, decisions 3 and 4):
    /// kept in its log as the main log's are, bounded the same way, within
    /// [`CHILD_PLANS_LIMIT`] for the log's plans together. A plan past it
    /// isn't kept, and the log says so; text for no Markdown plan the log
    /// holds is dropped. Nothing is dismissed in a subagent's log.
    pub(super) fn child_plan(&mut self, thread: ThreadId, change: PlanChange) {
        let child = Thread::Child(thread);
        let Some(log) = self.log(child) else {
            return;
        };
        let at_limit = || {
            format!(
                "the agent's plan wasn't kept: this subagent's plans are at their limit of {} KiB",
                CHILD_PLANS_LIMIT / 1024
            )
        };
        match change {
            PlanChange::Set { plan, .. } => {
                if plan.id.len() > MAX_PLAN_ID || plan.id.chars().any(char::is_control) {
                    return;
                }
                if plan.id != STEPS_PLAN && log.transcript.plan(STEPS_PLAN).is_some() {
                    self.emit_in(child, Event::PlanRemoved { id: STEPS_PLAN.to_owned() });
                }
                let Some(log) = self.log(child) else {
                    return;
                };
                let (plan, _) = bounded(plan);
                if log.transcript.plan(&plan.id) == Some(&plan) {
                    return;
                }
                let others = others_len(log.transcript.plans(), &plan.id);
                if others.saturating_add(plan_len(&plan)) > CHILD_PLANS_LIMIT {
                    self.notice_in(child, NoticeLevel::Warning, NoticeWeight::Normal, at_limit());
                    return;
                }
                self.emit_in(child, Event::Plan { plan });
            }
            PlanChange::Append { id, text } => {
                let Some(Plan {
                    body: PlanBody::Markdown { text: held, path, cut: false },
                    ..
                }) = log.transcript.plan(&id).cloned()
                else {
                    return;
                };
                let (kept, was_cut) = cleaned_within(&text, PLAN_TEXT.saturating_sub(held.len()));
                if kept.is_empty() && !was_cut {
                    return;
                }
                let grown = Plan {
                    id: id.clone(),
                    body: PlanBody::Markdown { text: format!("{held}{kept}"), path, cut: was_cut },
                };
                if others_len(log.transcript.plans(), &id).saturating_add(plan_len(&grown)) > CHILD_PLANS_LIMIT {
                    self.notice_in(child, NoticeLevel::Warning, NoticeWeight::Normal, at_limit());
                    return;
                }
                let pieces: Vec<&str> = chunks(&kept).collect();
                let last = pieces.len().saturating_sub(1);
                for (at, piece) in pieces.into_iter().enumerate() {
                    self.emit_in(
                        child,
                        Event::PlanAppended {
                            id: id.clone(),
                            text: piece.to_owned(),
                            cut: was_cut && at == last,
                        },
                    );
                }
            }
            PlanChange::Removed { id } => {
                if log.transcript.plan(&id).is_some() {
                    self.emit_in(child, Event::PlanRemoved { id });
                }
            }
            PlanChange::Unreadable { what } => {
                self.notice_in(
                    child,
                    NoticeLevel::Warning, NoticeWeight::Normal,
                    format!("the agent sent a plan Brindle can't read: {what}"),
                );
            }
        }
    }

    /// Antigravity's `update_steps` call `call` in `thread`'s log, whose
    /// whole list the decoder read as `steps` (OpenSpec change
    /// `agents-antigravity-steps`): the plan [`STEPS_PLAN`] set to it, as
    /// an ACP plan is (so bounds, the dismissed record, checkpoints and
    /// the dump are the same), or removed when the list is empty. Answers
    /// whether the plan took the call, so the caller leaves its row out;
    /// it didn't when:
    /// - the agent isn't Antigravity (the name it gave `initialize`, which
    ///   the checkpoint keeps);
    /// - the call failed;
    /// - the log holds or has dismissed a plan the agent sent as an ACP
    ///   plan, which wins (and an ACP plan that comes later takes the
    ///   steps' plan away, in [`Step::plan_change`]);
    /// - the call already has a row, which a permission request made: the
    ///   plan is set all the same, and the row goes on as any call's.
    ///
    /// Applied during a muted replay as any plan is, so a replay ends with
    /// the last list.
    pub(super) fn steps_update(&mut self, thread: Thread, update: &Update) -> bool {
        let (call, failed, steps) = if let Update::ToolCall(call) = update {
            (&call.call, call.status == ToolStatus::Failed, &call.detail.steps)
        } else if let Update::ToolChanged(change) = update {
            (&change.call, change.status == Patch::Set(ToolStatus::Failed), &change.detail.steps)
        } else {
            return false;
        };
        match steps {
            Some(steps) => self.steps_call(thread, call, failed, steps),
            None => false,
        }
    }

    fn steps_call(&mut self, thread: Thread, call: &str, failed: bool, steps: &[PlanItem]) -> bool {
        if failed || self.s.usage.agent != ANTIGRAVITY {
            return false;
        }
        let acp = self.log(thread).is_some_and(|log| log.transcript.plans().iter().any(|plan| plan.id != STEPS_PLAN))
            || (thread == Thread::Main && self.s.dismissed.keys().any(|id| id != STEPS_PLAN));
        if acp || self.log(thread).is_none() {
            return false;
        }
        let change = if steps.is_empty() {
            PlanChange::Removed { id: STEPS_PLAN.to_owned() }
        } else {
            PlanChange::Set {
                plan: Plan {
                    id: STEPS_PLAN.to_owned(),
                    body: PlanBody::Items { items: steps.to_vec(), omitted: 0 },
                },
                unreadable: 0,
            }
        };
        let row = self.tool(thread, &bound(clean(call))).is_some();
        match thread {
            Thread::Main => self.plan_change(change),
            Thread::Child(child) => self.child_plan(child, change),
        }
        !row
    }

    /// Whether the agent replays a conversation whose updates aren't
    /// shown: its plans still apply (decision 11), its notices don't.
    fn muted(&self) -> bool {
        matches!(
            self.s.phase,
            Phase::Loading {
                replay: Replay::Muted { .. },
                end: ReplayEnd::Open,
                ..
            }
        )
    }
}

/// The id of the plan Antigravity's `update_steps` keeps, which no ACP
/// plan of its own sends (`agents-antigravity-steps`).
pub(super) const STEPS_PLAN: &str = "antigravity-steps";

/// The name Antigravity gives `initialize` as `agentInfo.name`.
const ANTIGRAVITY: &str = "Antigravity ACP Server";

/// How many bytes a plan takes of [`PLANS_LIMIT`]: its `Plan` event,
/// encoded.
pub(super) fn plan_len(plan: &Plan) -> usize {
    Event::Plan { plan: plan.clone() }.encoded_len()
}

/// What the plans in `plans` other than `id` take of a plans limit.
fn others_len(plans: &[Plan], id: &str) -> usize {
    plans.iter().filter(|other| other.id != id).map(plan_len).sum()
}

/// `plan` as the session keeps it (decision 3), and how many items it was
/// sent with when it is a checklist: at most [`MAX_PLAN_ITEMS`] items, the
/// rest counted in `omitted`; every text cleaned, an item's cut at
/// [`PLAN_ITEM_TEXT`], a Markdown text at [`PLAN_TEXT`] with `cut`, a path
/// at [`MAX_PATH`] and an unknown status or priority's name at
/// [`MAX_PLAN_NAME`]. Each text is cut before it is cleaned, so a long one
/// costs only its bound, and again after.
/// The id prefix of Claude's plan-mode plan, the rest its ExitPlanMode
/// call's id (`agents-air-background-work`, decision 11).
const PLAN_MODE: &str = "plan-mode:";

/// The plan file kept for tool call `call`, if one is.
fn plan_file<'a>(files: &'a VecDeque<(String, String)>, call: &str) -> Option<&'a str> {
    files.iter().find(|(id, _)| id == call).map(|(_, path)| path.as_str())
}

/// Whether `path` is a plan file Brindle keeps: absolute on either
/// platform an agent runs on, within [`MAX_PATH`], and with no control
/// character, so it is never cut or cleaned into naming another file.
fn usable_plan_file(path: &str) -> bool {
    path.len() <= MAX_PATH && !path.chars().any(char::is_control) && absolute(path)
}

/// Keeps `path` as the plan file of tool call `call` in `files`, oldest
/// out first past [`MAX_PLAN_FILES`]; a call id past [`MAX_PLAN_ID`],
/// which no plan id could name, or a path Brindle doesn't keep, is left
/// out. A call already held takes the new path in its place.
pub(in crate::acp) fn keep_plan_file(files: &mut VecDeque<(String, String)>, call: &str, path: &str) {
    if call.len() > MAX_PLAN_ID || !usable_plan_file(path) {
        return;
    }
    if let Some((_, held)) = files.iter_mut().find(|(id, _)| id == call) {
        path.clone_into(held);
        return;
    }
    if files.len() >= MAX_PLAN_FILES {
        files.pop_front();
    }
    files.push_back((call.to_owned(), path.to_owned()));
}

pub(super) fn bounded(plan: Plan) -> (Plan, Option<usize>) {
    let Plan { id, body } = plan;
    match body {
        PlanBody::Items { items, omitted } => {
            let sent = items.len();
            let kept: Vec<PlanItem> = items.into_iter().take(MAX_PLAN_ITEMS).map(bounded_item).collect();
            let omitted = omitted.saturating_add(u32::try_from(sent - kept.len()).unwrap_or(u32::MAX));
            let body = PlanBody::Items { items: kept, omitted };
            (Plan { id, body }, Some(sent))
        }
        PlanBody::Markdown { text, path, cut } => {
            let (text, was_cut) = cleaned_within(&text, PLAN_TEXT);
            let path = path.map(|path| cleaned_within(&path, MAX_PATH).0);
            let body = PlanBody::Markdown {
                text,
                path,
                cut: cut || was_cut,
            };
            (Plan { id, body }, None)
        }
    }
}

fn bounded_item(item: PlanItem) -> PlanItem {
    let PlanItem { text, status, priority } = item;
    let name = |name: String| cleaned_within(&name, MAX_PLAN_NAME).0;
    PlanItem {
        text: cleaned_within(&text, PLAN_ITEM_TEXT).0,
        status: match status {
            ItemStatus::Other { name: other } => ItemStatus::Other { name: name(other) },
            known @ (ItemStatus::Pending
            | ItemStatus::InProgress
            | ItemStatus::Completed
            | ItemStatus::Cancelled) => known,
        },
        priority: match priority {
            Priority::Other { name: other } => Priority::Other { name: name(other) },
            known @ (Priority::High | Priority::Medium | Priority::Low) => known,
        },
    }
}

/// `text` cleaned and cut to at most `limit` bytes at a character
/// boundary, and whether anything was cut.
fn cleaned_within(text: &str, limit: usize) -> (String, bool) {
    let mut prefix = limit.min(text.len());
    while !text.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let (kept, cut) = cut_at(clean(&text[..prefix]), limit);
    (kept, cut || prefix < text.len())
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::{Continuation, TEXT_CHUNK};

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    fn entry(content: &str, status: &str, priority: &str) -> Value {
        json!({"content": content, "status": status, "priority": priority})
    }

    /// v1's unnamed checklist.
    fn unnamed(entries: &[Value]) -> String {
        update(json!({"sessionUpdate": "plan", "entries": entries}))
    }

    /// A named checklist (`plan_update` of `type: "items"`).
    fn named(id: &str, entries: &[Value]) -> String {
        update(json!({"sessionUpdate": "plan_update",
            "plan": {"type": "items", "planId": id, "entries": entries}}))
    }

    fn markdown(id: &str, text: &str, path: Option<&str>) -> String {
        update(json!({"sessionUpdate": "plan_update",
            "plan": {"type": "markdown", "planId": id, "content": text, "path": path}}))
    }

    fn removed(id: &str) -> String {
        update(json!({"sessionUpdate": "plan_removed", "planId": id}))
    }

    fn item(text: &str, status: ItemStatus) -> PlanItem {
        PlanItem { text: text.into(), status, priority: Priority::Medium }
    }

    fn checklist(id: &str, items: Vec<PlanItem>) -> Plan {
        Plan { id: id.into(), body: PlanBody::Items { items, omitted: 0 } }
    }

    fn three() -> [Value; 3] {
        [
            entry("Read the test", "in_progress", "medium"),
            entry("Fix it", "pending", "medium"),
            entry("Run the tests", "pending", "medium"),
        ]
    }

    fn ids(agent: &Agent) -> Vec<String> {
        agent.s.transcript().plans().iter().map(|plan| plan.id.clone()).collect()
    }

    // --- `agents-air-background-work` 3.8: plan files ---------------------

    #[test]
    fn plan_files_are_kept_by_call_oldest_out_first_and_only_when_absolute_and_whole() {
        let mut files = VecDeque::new();
        for n in 0..MAX_PLAN_FILES + 2 {
            keep_plan_file(&mut files, &format!("call_{n}"), &format!("/plans/{n}.md"));
        }
        assert_eq!(files.len(), MAX_PLAN_FILES);
        assert_eq!(files.front().map(|(call, _)| call.as_str()), Some("call_2"));
        keep_plan_file(&mut files, "call_5", r"C:\plans\again.md");
        assert_eq!(plan_file(&files, "call_5"), Some(r"C:\plans\again.md"));
        assert_eq!(files.len(), MAX_PLAN_FILES, "a held call takes the new path in its place");
        let mut files = VecDeque::new();
        for (call, path) in [
            ("a", "plans/relative.md"),
            ("b", "/plans/with\nnewline.md"),
            ("c", &format!("/{}", "p".repeat(MAX_PATH))),
            (&"i".repeat(MAX_PLAN_ID + 1), "/plans/x.md"),
        ] {
            keep_plan_file(&mut files, call, path);
        }
        assert!(files.is_empty(), "{files:?}");
        keep_plan_file(&mut files, "unc", r"\\host\share\plan.md");
        assert_eq!(files.len(), 1);
    }

    #[test]
    fn a_plan_mode_plan_with_no_path_takes_its_calls_and_one_with_a_path_keeps_its_own() {
        let mut agent = Agent::ready();
        agent.turn("plan");
        agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "call_1", "title": "ExitPlanMode",
            "kind": "switch_mode", "status": "pending", "rawInput": {"plan": "# P", "planFilePath": "/home/u/.claude/plans/p.md"}})));
        agent.feed(&markdown("plan-mode:call_1", "# P", None));
        agent.feed(&markdown("plan-mode:call_2", "# Q", None));
        agent.feed(&markdown("plan-mode:call_1x", "# R", Some("/elsewhere.md")));
        let path = |id: &str| match &agent.s.transcript().plan(id).expect("a plan").body {
            PlanBody::Markdown { path, .. } => path.clone(),
            PlanBody::Items { .. } => None,
        };
        assert_eq!(path("plan-mode:call_1").as_deref(), Some("/home/u/.claude/plans/p.md"));
        assert_eq!(path("plan-mode:call_2"), None, "no call named");
        assert_eq!(path("plan-mode:call_1x").as_deref(), Some("/elsewhere.md"));
    }

    // --- 2.3: keeping, bounding and dismissing ----------------------------

    #[test]
    fn a_plan_is_kept_and_its_next_state_replaces_it() {
        let mut agent = Agent::ready();
        let out = agent.feed(&unnamed(&three()));
        assert_eq!(shape(&out.events), ["plan"]);
        let first = checklist("", vec![
            item("Read the test", ItemStatus::InProgress),
            item("Fix it", ItemStatus::Pending),
            item("Run the tests", ItemStatus::Pending),
        ]);
        assert_eq!(agent.s.transcript().plans(), [first]);
        let out = agent.feed(&unnamed(&[
            entry("Read the test", "completed", "medium"),
            entry("Fix it", "in_progress", "medium"),
            entry("Run the tests", "pending", "medium"),
        ]));
        assert_eq!(shape(&out.events), ["plan"]);
        let plans = agent.s.transcript().plans();
        assert_eq!(plans.len(), 1, "one plan, replaced");
        let PlanBody::Items { items, .. } = &plans[0].body else { panic!("a checklist") };
        assert_eq!(items[0].status, ItemStatus::Completed);
        assert_eq!(items[1].status, ItemStatus::InProgress);
        // The same plan again sends nothing.
        let again = agent.feed(&unnamed(&[
            entry("Read the test", "completed", "medium"),
            entry("Fix it", "in_progress", "medium"),
            entry("Run the tests", "pending", "medium"),
        ]));
        assert!(again.events.is_empty(), "{:?}", again.events);
        // Nor a checkpoint, a line to the agent or a notice: a repeat
        // (Claude repeats its whole list) costs nothing.
        assert_eq!((again.checkpoint, again.stdin.is_empty()), (None, true));
        assert!(agent.notices().is_empty(), "{:?}", agent.notices());
    }

    #[test]
    fn named_plans_are_kept_in_the_order_set_and_removed_by_id() {
        let mut agent = Agent::ready();
        agent.feed(&named("a", &three()));
        agent.feed(&markdown("design", "# Migration\nMove it.", Some("/p/PLAN.md")));
        agent.feed(&named("b", &three()));
        assert_eq!(ids(&agent), ["a", "design", "b"]);
        // A plan sent again under its id as the other type replaces it in
        // place.
        agent.feed(&markdown("a", "now text", None));
        assert_eq!(ids(&agent), ["a", "design", "b"]);
        assert!(matches!(&agent.s.transcript().plans()[0].body, PlanBody::Markdown { text, path: None, cut: false } if text == "now text"));
        assert!(matches!(&agent.s.transcript().plans()[1].body,
            PlanBody::Markdown { path: Some(path), .. } if path == "/p/PLAN.md"));
        let out = agent.feed(&removed("a"));
        assert_eq!(out.events, [Event::PlanRemoved { id: "a".into() }]);
        assert_eq!(ids(&agent), ["design", "b"]);
        // One the session doesn't hold changes nothing.
        assert!(agent.feed(&removed("zz")).events.is_empty());
        // v1's empty checklist removes the unnamed plan.
        agent.feed(&unnamed(&three()));
        let out = agent.feed(&unnamed(&[]));
        assert_eq!(out.events, [Event::PlanRemoved { id: String::new() }]);
        assert_eq!(ids(&agent), ["design", "b"]);
    }

    #[test]
    fn forty_small_plans_are_all_kept() {
        let mut agent = Agent::ready();
        for n in 0..40 {
            agent.feed(&named(&format!("p{n}"), &three()));
        }
        assert_eq!(agent.s.transcript().plans().len(), 40);
    }

    #[test]
    fn a_plan_past_256_items_keeps_the_first_with_one_notice() {
        let mut agent = Agent::ready();
        let entries: Vec<Value> = (0..300).map(|n| entry(&format!("step {n}"), "pending", "low")).collect();
        let out = agent.feed(&unnamed(&entries));
        assert_eq!(shape(&out.events), ["plan", "added notice"]);
        let PlanBody::Items { items, omitted } = &agent.s.transcript().plans()[0].body else { panic!() };
        assert_eq!((items.len(), *omitted), (256, 44));
        assert_eq!(items[255].text, "step 255");
        assert_eq!(
            agent.notices(),
            ["the agent's plan: it has 300 items, and the first 256 are kept"]
        );
        // Resent unchanged: no event, and no second notice.
        assert!(agent.feed(&unnamed(&entries)).events.is_empty());
        assert_eq!(agent.notices().len(), 1);
    }

    #[test]
    fn an_unreadable_item_is_left_out_with_a_notice() {
        let mut agent = Agent::ready();
        agent.feed(&unnamed(&[
            entry("one", "pending", "high"),
            json!({"status": "pending", "priority": "high"}),
            entry("three", "pending", "high"),
        ]));
        let PlanBody::Items { items, .. } = &agent.s.transcript().plans()[0].body else { panic!() };
        let texts: Vec<&str> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(texts, ["one", "three"]);
        assert_eq!(agent.notices(), ["the agent's plan: 1 item couldn't be read"]);
    }

    #[test]
    fn texts_are_cleaned_and_bounded() {
        let mut agent = Agent::ready();
        let long = format!("{}é", "a".repeat(PLAN_ITEM_TEXT - 1));
        agent.feed(&unnamed(&[entry(&format!("bell\u{7}{long}"), "later", "urgent")]));
        let PlanBody::Items { items, .. } = &agent.s.transcript().plans()[0].body else { panic!() };
        assert!(items[0].text.starts_with("bell\u{FFFD}"));
        assert!(items[0].text.len() <= PLAN_ITEM_TEXT);
        assert_eq!(items[0].status, ItemStatus::Other { name: "later".into() });
        assert_eq!(items[0].priority, Priority::Other { name: "urgent".into() });
        let text = "x".repeat(PLAN_TEXT + 10);
        agent.feed(&markdown("m", &text, Some(&"/p".repeat(MAX_PATH))));
        let plan = agent.s.transcript().plan("m").expect("kept");
        let PlanBody::Markdown { text, path, cut } = &plan.body else { panic!() };
        assert_eq!((text.len(), *cut), (PLAN_TEXT, true));
        assert!(path.as_ref().is_some_and(|path| path.len() == MAX_PATH));
        assert_eq!(agent.notices().last().map(String::as_str), Some("the agent's plan: its text is cut at 64 KiB"));
    }

    #[test]
    fn an_unknown_type_and_an_empty_id_are_noticed_and_kept_nothing() {
        let mut agent = Agent::ready();
        let out = agent.feed(&update(json!({"sessionUpdate": "plan_update",
            "plan": {"type": "graph", "planId": "g"}})));
        assert_eq!(shape(&out.events), ["added notice"]);
        agent.feed(&named("", &three()));
        assert!(agent.s.transcript().plans().is_empty());
        assert_eq!(
            agent.notices(),
            [
                "the agent sent a plan Brindle can't read: its type \"graph\"",
                "the agent sent a plan Brindle can't read: it has no plan id"
            ]
        );
    }

    #[test]
    fn plans_past_4_mib_together_are_refused_with_a_notice() {
        let mut agent = Agent::ready();
        let text = "x".repeat(PLAN_TEXT);
        let mut n = 0;
        while agent.s.transcript().plans().iter().map(plan_len).sum::<usize>() + plan_len(&Plan {
            id: format!("m{n}"),
            body: PlanBody::Markdown { text: text.clone(), path: None, cut: false },
        }) <= PLANS_LIMIT
        {
            agent.feed(&markdown(&format!("m{n}"), &text, None));
            n += 1;
        }
        let held = agent.s.transcript().plans().len();
        assert!(held > 60, "{held}");
        let out = agent.feed(&markdown(&format!("m{n}"), &text, None));
        assert_eq!(shape(&out.events), ["added notice"]);
        assert_eq!(agent.s.transcript().plans().len(), held);
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("the agent's plan wasn't kept: the session's plans are at their limit of 4 MiB")
        );
        // A held plan can still change within the limit.
        let out = agent.feed(&markdown("m0", "short", None));
        assert_eq!(shape(&out.events), ["plan"]);
    }

    #[test]
    fn a_finished_plan_is_kept_through_the_turns_end_and_the_next_prompt() {
        let mut agent = Agent::ready();
        let id = agent.turn("go");
        agent.feed(&unnamed(&[entry("Only step", "completed", "medium")]));
        agent.end(id, "end_turn");
        agent.turn("again");
        assert_eq!(ids(&agent), [""]);
    }

    #[test]
    fn a_dismissed_plan_stays_away_until_the_agent_changes_it() {
        let mut agent = Agent::ready();
        agent.feed(&unnamed(&three()));
        let before = agent.sent.len();
        let out = agent.cmd(Command::DismissPlan { plan: Some(String::new()) });
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(out.events, [Event::PlanRemoved { id: String::new() }]);
        assert_eq!(out.checkpoint, Some(Moment::Dismissed));
        assert_eq!(agent.sent.len(), before, "the agent isn't told");
        // The same plan again stays away.
        assert!(agent.feed(&unnamed(&three())).events.is_empty());
        assert!(agent.s.transcript().plans().is_empty());
        // Progress brings it back, and drops the record.
        let mut moved = three();
        moved[0] = entry("Read the test", "completed", "medium");
        let out = agent.feed(&unnamed(&moved));
        assert_eq!(shape(&out.events), ["plan"]);
        assert!(agent.s.dismissed.is_empty());
        // The agent removing a dismissed plan drops its record.
        agent.cmd(Command::DismissPlan { plan: None });
        assert_eq!(agent.s.dismissed.len(), 1);
        assert!(agent.feed(&unnamed(&[])).events.is_empty());
        assert!(agent.s.dismissed.is_empty());
        agent.feed(&unnamed(&moved));
        assert_eq!(ids(&agent), [""], "no record keeps it away now");
    }

    #[test]
    fn dismissing_every_plan_and_one_that_isnt_there() {
        let mut agent = Agent::ready();
        assert_eq!(
            agent.cmd(Command::DismissPlan { plan: None }).reply,
            Some(Err(Refused::NoSuchPlan { id: None }))
        );
        agent.feed(&named("a", &three()));
        agent.feed(&named("b", &three()));
        assert_eq!(
            agent.cmd(Command::DismissPlan { plan: Some("c".into()) }).reply,
            Some(Err(Refused::NoSuchPlan { id: Some("c".into()) }))
        );
        assert_eq!(Refused::NoSuchPlan { id: Some("c".into()) }.to_string(), "the session has no plan \"c\"");
        assert_eq!(Refused::NoSuchPlan { id: None }.to_string(), "the session has no plan");
        let out = agent.cmd(Command::DismissPlan { plan: None });
        assert_eq!(
            out.events,
            [Event::PlanRemoved { id: "a".into() }, Event::PlanRemoved { id: "b".into() }]
        );
        assert!(agent.s.transcript().plans().is_empty());
        assert_eq!(agent.s.dismissed.keys().collect::<Vec<_>>(), ["a", "b"]);
    }

    // --- 2.3a: an agent that stops and one that continues -----------------

    /// [`Agent::ended`] with a plan of three items held and `b` dismissed.
    fn ended_with_plans() -> Agent {
        let mut agent = Agent::ready_offering(both());
        let id = agent.turn("first");
        agent.feed(&unnamed(&three()));
        agent.feed(&named("b", &three()));
        agent.cmd(Command::DismissPlan { plan: Some("b".into()) });
        agent.end(id, "end_turn");
        agent.exit();
        agent
    }

    #[test]
    fn plans_stay_when_the_agent_stops_and_a_stopped_agents_plan_can_be_dismissed() {
        for stop in ["exit", "lost", "fault"] {
            let mut agent = Agent::ready();
            agent.feed(&unnamed(&three()));
            match stop {
                "exit" => {
                    agent.exit();
                }
                "lost" => {
                    agent.step(Input::Lost { message: "gone" });
                }
                _ => {
                    agent.step(Input::Fault { reason: "boom".into() });
                }
            }
            assert_eq!(ids(&agent), [""], "{stop}");
            let out = agent.cmd(Command::DismissPlan { plan: None });
            assert_eq!(out.reply, Some(Ok(())), "{stop}");
            assert!(agent.s.transcript().plans().is_empty(), "{stop}");
        }
    }

    #[test]
    fn a_resume_keeps_the_plans_and_the_dismissed_records() {
        let mut agent = ended_with_plans();
        let id = agent.restart();
        agent.feed(&initialized(id, both()));
        let out = agent.feed(&result(id + 1, json!({})));
        assert!(!out.events.iter().any(|event| matches!(event, Event::PlanRemoved { .. })));
        assert_eq!(ids(&agent), [""]);
        assert_eq!(agent.s.dismissed.keys().collect::<Vec<_>>(), ["b"]);
        // The dismissed one resent unchanged still stays away.
        assert!(agent.feed(&named("b", &three())).events.is_empty());
    }

    #[test]
    fn a_muted_loads_replayed_plans_apply_uncounted_and_a_dismissed_one_stays_away() {
        let mut agent = ended_with_plans();
        let id = agent.restart();
        agent.feed(&initialized(id, load_only()));
        // The replay: the plan's earlier state, then its last, then the
        // dismissed one unchanged.
        let mut earlier = three();
        earlier[0] = entry("Read the test", "pending", "medium");
        let out = agent.feed(&unnamed(&earlier));
        assert_eq!(shape(&out.events), ["plan"], "applied while muted");
        agent.feed(&unnamed(&three()));
        assert!(agent.feed(&named("b", &three())).events.is_empty());
        let out = agent.feed(&result(id + 1, json!(null)));
        assert_eq!(shape(&out.events), ["conversation", "added notice", "agent ready"]);
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("conversation continued; the agent's replay of 0 updates wasn't shown"),
            "plans aren't counted"
        );
        assert_eq!(ids(&agent), [""]);
        let PlanBody::Items { items, .. } = &agent.s.transcript().plans()[0].body else { panic!() };
        assert_eq!(items[0].status, ItemStatus::InProgress, "the last state replayed");
    }

    #[test]
    fn a_muted_replays_plan_writes_no_notice() {
        let mut agent = Agent::ended();
        let id = agent.restart();
        agent.feed(&initialized(id, load_only()));
        let entries: Vec<Value> = (0..300).map(|n| entry(&format!("s{n}"), "pending", "low")).collect();
        let out = agent.feed(&unnamed(&entries));
        assert_eq!(shape(&out.events), ["plan"]);
        let out = agent.feed(&update(json!({"sessionUpdate": "plan_update", "plan": {"type": "graph", "planId": "g"}})));
        assert!(out.events.is_empty());
    }

    #[test]
    fn a_new_conversation_removes_the_plans_and_the_records() {
        // A choice of no conversation starts one with `session/new`.
        let mut agent = Agent::new();
        agent.s = AgentSession::choosing("/home/u/src".into(), "0.3.0".into(), PathStyle::Posix);
        agent.spawned();
        agent.feed(&initialized(1, json!({"sessionCapabilities": {"list": {}}})));
        // An agent of the session sent plans before (the log holds them
        // from an earlier conversation of the zone).
        agent.feed(&named("old", &three()));
        assert_eq!(ids(&agent), ["old"]);
        agent.s.dismissed.insert("gone".into(), checklist("gone", Vec::new()));
        agent.choose(None);
        let id = agent.last("session/new")["id"].as_u64().expect("an id");
        let out = agent.feed(&result(id, json!({"sessionId": "s9"})));
        assert!(out.events.contains(&Event::PlanRemoved { id: "old".into() }), "{:?}", shape(&out.events));
        assert!(agent.s.transcript().plans().is_empty());
        assert!(agent.s.dismissed.is_empty());
    }

    #[test]
    fn a_fresh_logs_load_keeps_the_plans_its_replay_brought() {
        let mut agent = Agent::new();
        agent.s = AgentSession::continuing(conversation_s1(Continuation::Load), "0.3.0".into(), PathStyle::Posix);
        agent.spawned();
        agent.feed(&initialized(1, both()));
        agent.feed(&unnamed(&three()));
        let id = agent.last("session/load")["id"].as_u64().expect("an id");
        let out = agent.feed(&result(id, json!(null)));
        assert!(!out.events.iter().any(|event| matches!(event, Event::PlanRemoved { .. })));
        assert_eq!(ids(&agent), [""]);
    }

    // --- appended plan text (`agents-air-codex`, decision 6) --------------

    /// A Markdown plan update carrying AIR's `contentDelta`, its own text
    /// empty, as Codex sends it.
    fn delta(id: &str, text: &str) -> String {
        update(json!({"sessionUpdate": "plan_update",
            "plan": {"type": "markdown", "planId": id, "content": ""},
            "_meta": {"jetbrains": {"air": {"version": 1, "contentDelta": text}}}}))
    }

    fn markdown_text(agent: &Agent, id: &str) -> Option<(String, bool)> {
        match &agent.s.transcript().plan(id)?.body {
            PlanBody::Markdown { text, cut, .. } => Some((text.clone(), *cut)),
            PlanBody::Items { .. } => None,
        }
    }

    #[test]
    fn appended_text_grows_the_held_plan_and_clients_get_it_alone() {
        let mut agent = Agent::ready();
        agent.feed(&markdown("p1", "1. Read it.", Some("/p/PLAN.md")));
        let out = agent.feed(&delta("p1", "\n2. Fix it."));
        assert_eq!(
            out.events,
            [Event::PlanAppended { id: "p1".into(), text: "\n2. Fix it.".into(), cut: false }]
        );
        assert_eq!(markdown_text(&agent, "p1"), Some(("1. Read it.\n2. Fix it.".into(), false)));
        assert!(matches!(&agent.s.transcript().plan("p1").map(|plan| &plan.body),
            Some(PlanBody::Markdown { path: Some(path), .. }) if path == "/p/PLAN.md"));
        // An empty delta sends nothing.
        assert!(agent.feed(&delta("p1", "")).events.is_empty());
        // The whole plan again replaces it.
        let out = agent.feed(&markdown("p1", "1. Read it.\n2. Fix it well.", None));
        assert_eq!(shape(&out.events), ["plan"]);
        assert_eq!(markdown_text(&agent, "p1"), Some(("1. Read it.\n2. Fix it well.".into(), false)));
        assert!(agent.notices().is_empty(), "{:?}", agent.notices());
    }

    #[test]
    fn appended_text_is_cleaned_sent_in_pieces_and_cut_at_the_plan_bound() {
        let mut agent = Agent::ready();
        agent.feed(&markdown("p1", "start", None));
        // Cleaned, and within one event: the plan's bound is a piece's.
        const _: () = assert!(PLAN_TEXT <= TEXT_CHUNK);
        let long = format!("bell\u{7}{}", "x".repeat(PLAN_TEXT / 2));
        let out = agent.feed(&delta("p1", &long));
        assert_eq!(shape(&out.events), ["plan appended"]);
        assert!(out.events.iter().all(|event| event.encoded_len() <= brindle_transcript::MAX_EVENT));
        let (text, cut) = markdown_text(&agent, "p1").expect("held");
        assert!(text.starts_with("startbell\u{FFFD}") && !cut);
        // Past `PLAN_TEXT`: what fits is kept, the plan marked cut, one
        // notice; later text adds nothing.
        let out = agent.feed(&delta("p1", &"y".repeat(PLAN_TEXT)));
        let last = out.events.iter().rev().find(|event| matches!(event, Event::PlanAppended { .. }));
        assert!(matches!(last, Some(Event::PlanAppended { cut: true, .. })), "{:?}", shape(&out.events));
        let (text, cut) = markdown_text(&agent, "p1").expect("held");
        assert_eq!((text.len(), cut), (PLAN_TEXT, true));
        assert_eq!(agent.notices(), ["the agent's plan: its text is cut at 64 KiB"]);
        assert!(agent.feed(&delta("p1", "more")).events.is_empty());
        assert_eq!(agent.notices().len(), 1);
    }

    #[test]
    fn appended_text_with_nowhere_to_go_is_noticed_and_kept_nowhere() {
        let mut agent = Agent::ready();
        let out = agent.feed(&delta("p9", "text"));
        assert_eq!(shape(&out.events), ["added notice"]);
        agent.feed(&named("c", &three()));
        agent.feed(&delta("c", "text"));
        assert_eq!(ids(&agent), ["c"]);
        assert_eq!(
            agent.notices(),
            [
                "the agent sent plan text Brindle couldn't place: it has no such Markdown plan",
                "the agent sent plan text Brindle couldn't place: it has no such Markdown plan"
            ]
        );
        // The agent's next whole plan is kept as any is.
        agent.feed(&markdown("p9", "1. Now whole.", None));
        assert_eq!(markdown_text(&agent, "p9"), Some(("1. Now whole.".into(), false)));
    }

    #[test]
    fn appended_text_with_nowhere_to_go_is_noticed_once_per_plan() {
        const NOWHERE: &str = "the agent sent plan text Brindle couldn't place: it has no such Markdown plan";
        let mut agent = Agent::ready();
        // Codex streams a delta every 150 ms: one notice for the lot.
        for _ in 0..40 {
            agent.feed(&delta("p9", "more"));
        }
        assert_eq!(agent.notices(), [NOWHERE]);
        // Another id is said once too.
        agent.feed(&delta("p8", "more"));
        agent.feed(&delta("p8", "more"));
        assert_eq!(agent.notices(), [NOWHERE, NOWHERE]);
        // Once a whole plan of the id is kept and then removed, text with
        // nowhere to go is said again, once.
        agent.feed(&markdown("p9", "1. Now whole.", None));
        agent.feed(&removed("p9"));
        agent.feed(&delta("p9", "more"));
        agent.feed(&delta("p9", "more"));
        assert_eq!(agent.notices(), [NOWHERE, NOWHERE, NOWHERE]);
    }

    #[test]
    fn an_unreadable_delta_is_noticed_and_never_empties_the_plan() {
        let mut agent = Agent::ready();
        agent.feed(&markdown("p1", "1. Read it.", None));
        agent.feed(&update(json!({"sessionUpdate": "plan_update",
            "plan": {"type": "markdown", "planId": "p1", "content": ""},
            "_meta": {"jetbrains": {"air": {"version": 1, "contentDelta": 7}}}})));
        assert_eq!(markdown_text(&agent, "p1"), Some(("1. Read it.".into(), false)));
        assert_eq!(agent.notices(), ["the agent sent a plan Brindle can't read: its appended text"]);
    }

    #[test]
    fn text_appended_to_a_dismissed_plan_brings_it_back_whole() {
        let mut agent = Agent::ready();
        agent.feed(&markdown("p1", "1. Read it.", None));
        agent.cmd(Command::DismissPlan { plan: Some("p1".into()) });
        let out = agent.feed(&delta("p1", "\n2. Fix it."));
        assert_eq!(shape(&out.events), ["plan"]);
        assert_eq!(markdown_text(&agent, "p1"), Some(("1. Read it.\n2. Fix it.".into(), false)));
        assert!(agent.s.dismissed.is_empty());
    }

    #[test]
    fn a_muted_replays_misplaced_delta_writes_no_notice() {
        let mut agent = Agent::ended();
        let id = agent.restart();
        agent.feed(&initialized(id, load_only()));
        let out = agent.feed(&delta("p9", "text"));
        assert!(out.events.is_empty(), "{:?}", out.events);
    }

    #[test]
    fn a_plan_streamed_across_a_core_restart_keeps_growing() {
        let mut agent = Agent::ready();
        agent.feed(&markdown("p1", "1. Read it.", None));
        let bytes = crate::acp::checkpoint::encode(&agent.s).expect("it fits").bytes;
        agent.s = crate::acp::checkpoint::decode(&bytes, agent.now).expect("it decodes");
        let out = agent.feed(&delta("p1", "\n2. Fix it."));
        assert_eq!(shape(&out.events), ["plan appended"]);
        assert_eq!(markdown_text(&agent, "p1"), Some(("1. Read it.\n2. Fix it.".into(), false)));
    }

    // --- Antigravity's `update_steps` (`agents-antigravity-steps`) --------

    fn step(title: &str, status: &str) -> Value {
        json!({"title": title, "status": status})
    }

    /// An `update_steps` call as Antigravity sends it, with the whole list.
    fn steps(kind: &str, call: &str, status: &str, list: Value) -> String {
        update(json!({"sessionUpdate": kind, "toolCallId": call, "name": "update_steps", "args": {"steps": list},
            "status": status, "kind": "other", "title": "Run update_steps", "rawInput": {"steps": list}}))
    }

    fn two() -> Value {
        json!([step("Read it", "in_progress"), step("Fix it", "pending")])
    }

    fn rows(agent: &Agent) -> Vec<String> {
        agent
            .s
            .transcript()
            .entries()
            .filter_map(|(_, entry)| match entry {
                Entry::Tool { title, status, .. } => Some(format!("{title} {status:?}")),
                _ => None,
            })
            .collect()
    }

    fn texts(agent: &Agent, id: &str) -> Vec<(String, ItemStatus)> {
        match agent.s.transcript().plan(id).map(|plan| &plan.body) {
            Some(PlanBody::Items { items, .. }) => items.iter().map(|item| (item.text.clone(), item.status.clone())).collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn update_steps_is_the_plan_whole_each_time_and_has_no_row() {
        let mut agent = Agent::antigravity();
        let out = agent.feed(&steps("tool_call", "c1", "in_progress", two()));
        assert_eq!(shape(&out.events), ["plan"]);
        assert_eq!(
            texts(&agent, STEPS_PLAN),
            [("Read it".into(), ItemStatus::InProgress), ("Fix it".into(), ItemStatus::Pending)]
        );
        // The same list again as the call's update changes nothing.
        let out = agent.feed(&steps("tool_call_update", "c1", "completed", two()));
        assert!(out.events.is_empty(), "{:?}", shape(&out.events));
        // A newer call replaces the list as a whole.
        let newer = json!([step("Read it", "done"), step("Fix it", "in_progress"), step("Run it", "pending")]);
        let out = agent.feed(&steps("tool_call", "c2", "in_progress", newer));
        assert_eq!(shape(&out.events), ["plan"]);
        assert_eq!(texts(&agent, STEPS_PLAN).len(), 3);
        assert_eq!(texts(&agent, STEPS_PLAN)[0].1, ItemStatus::Completed);
        assert_eq!(ids(&agent), [STEPS_PLAN]);
        assert!(rows(&agent).is_empty(), "{:?}", rows(&agent));
    }

    #[test]
    fn an_empty_list_clears_the_plan() {
        let mut agent = Agent::antigravity();
        agent.feed(&steps("tool_call", "c1", "in_progress", two()));
        let out = agent.feed(&steps("tool_call", "c2", "in_progress", json!([])));
        assert_eq!(shape(&out.events), ["plan removed"]);
        assert!(ids(&agent).is_empty() && rows(&agent).is_empty());
        // And again with none held: nothing.
        assert!(agent.feed(&steps("tool_call", "c3", "in_progress", json!([]))).events.is_empty());
    }

    #[test]
    fn a_call_that_differs_stays_a_row_and_the_plan_stays_as_it_was() {
        let mut agent = Agent::antigravity();
        agent.feed(&steps("tool_call", "c1", "in_progress", two()));
        let held = agent.s.transcript().plans().to_vec();
        let odd: [Value; 6] = [
            json!([step("A", "blocked")]),
            json!([step("", "done")]),
            json!([{"status": "done"}]),
            json!([step("A", "done"), 3]),
            json!("A"),
            json!(null),
        ];
        for (n, list) in odd.into_iter().enumerate() {
            agent.feed(&steps("tool_call", &format!("odd{n}"), "in_progress", list));
        }
        // A call without the list, one by another name, and a failed one.
        agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "none", "name": "update_steps",
            "status": "in_progress", "kind": "other", "title": "Run update_steps"})));
        agent.feed(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "named", "name": "other_tool",
            "status": "in_progress", "kind": "other", "title": "Run update_steps",
            "rawInput": {"steps": [step("A", "done")]}})));
        agent.feed(&steps("tool_call", "failed", "failed", json!([step("A", "done")])));
        assert_eq!(agent.s.transcript().plans(), held);
        assert_eq!(rows(&agent).len(), 9, "{:?}", rows(&agent));
    }

    #[test]
    fn another_agents_update_steps_is_an_ordinary_tool_call() {
        let mut agent = Agent::ready();
        let out = agent.feed(&steps("tool_call", "c1", "in_progress", two()));
        assert!(!shape(&out.events).contains(&"plan".to_owned()));
        assert!(agent.s.transcript().plans().is_empty());
        assert_eq!(rows(&agent), ["Run update_steps InProgress"]);
    }

    #[test]
    fn a_permission_request_for_it_shows_as_usual_and_its_row_goes_on() {
        let mut agent = Agent::antigravity();
        agent.turn("go");
        let out = agent.feed(&permission(json!(7), "c1", &ALLOW_REJECT));
        assert!(!out.events.is_empty());
        agent.feed(&steps("tool_call", "c1", "in_progress", two()));
        agent.feed(&steps("tool_call_update", "c1", "completed", two()));
        // The plan is set; the row the request made is the call's, as any.
        assert_eq!(texts(&agent, STEPS_PLAN).len(), 2);
        assert_eq!(rows(&agent), ["Run update_steps Completed"]);
    }

    #[test]
    fn an_acp_plan_wins_over_the_steps() {
        let mut agent = Agent::antigravity();
        agent.feed(&steps("tool_call", "c1", "in_progress", two()));
        // An ACP plan that comes later takes the steps' plan away.
        let out = agent.feed(&unnamed(&three()));
        assert!(out.events.contains(&Event::PlanRemoved { id: STEPS_PLAN.into() }), "{:?}", shape(&out.events));
        assert_eq!(ids(&agent), [""]);
        // And while it is held, the steps are ordinary rows.
        let out = agent.feed(&steps("tool_call", "c2", "in_progress", two()));
        assert!(out.events.iter().all(|event| !matches!(event, Event::Plan { .. })), "{:?}", shape(&out.events));
        assert_eq!(ids(&agent), [""]);
        assert_eq!(rows(&agent), ["Run update_steps InProgress"]);
        // The same when the ACP plan was dismissed: its record still wins.
        agent.cmd(Command::DismissPlan { plan: None });
        agent.feed(&steps("tool_call", "c3", "in_progress", two()));
        assert!(agent.s.transcript().plans().is_empty());
    }

    #[test]
    fn a_dismissed_steps_plan_stays_away_until_the_list_changes() {
        let mut agent = Agent::antigravity();
        agent.feed(&steps("tool_call", "c1", "in_progress", two()));
        agent.cmd(Command::DismissPlan { plan: Some(STEPS_PLAN.into()) });
        assert!(agent.feed(&steps("tool_call", "c2", "in_progress", two())).events.is_empty());
        let out = agent.feed(&steps("tool_call", "c3", "in_progress", json!([step("Read it", "done")])));
        assert_eq!(shape(&out.events), ["plan"]);
        assert!(agent.s.dismissed.is_empty());
    }

    #[test]
    fn the_steps_plan_survives_a_core_restart_and_is_replaced_after_it() {
        let mut agent = Agent::antigravity();
        agent.feed(&steps("tool_call", "c1", "in_progress", two()));
        assert_eq!(agent.round_trip(), agent.s);
        agent.s = agent.round_trip();
        assert_eq!(texts(&agent, STEPS_PLAN).len(), 2);
        // The agent's name came back with it, so the next list is the plan.
        let newer = json!([step("Read it", "done")]);
        let out = agent.feed(&steps("tool_call", "c2", "in_progress", newer));
        assert_eq!(shape(&out.events), ["plan"]);
        assert_eq!(texts(&agent, STEPS_PLAN), [("Read it".into(), ItemStatus::Completed)]);
        assert!(rows(&agent).is_empty());
    }

    #[test]
    fn a_muted_replay_ends_with_the_last_list_and_leaves_the_rows_out() {
        let mut agent = Agent::ended();
        let id = agent.restart();
        agent.feed(&result(
            id,
            json!({"protocolVersion": 1, "agentCapabilities": load_only(),
                   "agentInfo": {"name": "Antigravity ACP Server", "version": "1.5.17"}}),
        ));
        agent.feed(&steps("tool_call", "c1", "in_progress", two()));
        agent.feed(&steps("tool_call_update", "c1", "completed", two()));
        agent.feed(&steps("tool_call", "c2", "in_progress", json!([step("Read it", "done"), step("Fix it", "done")])));
        assert_eq!(texts(&agent, STEPS_PLAN).len(), 2);
        assert_eq!(texts(&agent, STEPS_PLAN)[1].1, ItemStatus::Completed);
        let out = agent.feed(&result(id + 1, json!(null)));
        assert!(shape(&out.events).contains(&"agent ready".to_owned()), "{:?}", shape(&out.events));
        assert_eq!(ids(&agent), [STEPS_PLAN]);
        assert!(rows(&agent).is_empty(), "{:?}", rows(&agent));
    }

    #[test]
    fn bounded_counts_what_it_drops() {
        let items: Vec<PlanItem> = (0..MAX_PLAN_ITEMS + 2).map(|n| item(&n.to_string(), ItemStatus::Pending)).collect();
        let (plan, sent) = bounded(checklist("x", items));
        assert_eq!(sent, Some(MAX_PLAN_ITEMS + 2));
        assert!(matches!(plan.body, PlanBody::Items { ref items, omitted: 2 } if items.len() == MAX_PLAN_ITEMS));
        let (plan, sent) = bounded(Plan {
            id: "m".into(),
            body: PlanBody::Markdown { text: "é".repeat(PLAN_TEXT), path: None, cut: false },
        });
        assert_eq!(sent, None);
        let PlanBody::Markdown { text, cut, .. } = plan.body else { panic!() };
        assert!(cut && text.len() <= PLAN_TEXT && text.chars().all(|c| c == 'é'));
    }
}
