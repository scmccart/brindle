//! The agent's plans (OpenSpec change `agents-plans`, decisions 3, 4, 11
//! and 12): kept in the log by id as session state, not entries, each
//! bounded and cleaned here before its [`Event::Plan`], and never cleared
//! by Brindle on its own. A plan goes when the agent removes it, when a
//! client dismisses it, or when the session opens a new ACP session. A
//! dismissed plan's record (`AgentSession::dismissed`) keeps an unchanged
//! resend away; one that differs brings it back. Pure, as the rest of the
//! reducer.

use brindle_transcript::{
    Event, ItemStatus, MAX_PATH, MAX_PLAN_ITEMS, NoticeLevel, PLAN_ITEM_TEXT, PLAN_TEXT,
    PLANS_LIMIT, Plan, PlanBody, PlanItem, Priority, clean,
};

use crate::acp::forms::PlanChange;
use crate::acp::limits::{MAX_PLAN_ID, MAX_PLAN_NAME};

use super::text::cut_at;
use super::{Moment, Phase, Refused, Replay, Step};

impl Step<'_> {
    /// A plan the agent sent or removed.
    pub(super) fn plan_change(&mut self, change: PlanChange) {
        match change {
            PlanChange::Set { plan, unreadable } => self.agent_plan(plan, unreadable),
            PlanChange::Removed { id } => self.agent_removed_plan(&id),
            PlanChange::Unreadable { what } => {
                if !self.muted() {
                    self.notice(
                        NoticeLevel::Warning,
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
                    NoticeLevel::Warning,
                    "the agent sent a plan Brindle can't read: its id is too long or holds a control character".into(),
                );
            }
            return;
        }
        let (plan, sent_items) = bounded(sent);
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
                    NoticeLevel::Warning,
                    format!(
                        "the agent's plan wasn't kept: the session's plans are at their limit of {} MiB",
                        PLANS_LIMIT / (1024 * 1024)
                    ),
                );
            }
            return;
        }
        self.s.dismissed.remove(&plan.id);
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
            said.push(format!(
                "it has {sent} items, and the first {kept} are kept"
            ));
        }
        if unreadable > 0 {
            let items = if unreadable == 1 { "item" } else { "items" };
            said.push(format!("{unreadable} {items} couldn't be read"));
        }
        if cut {
            said.push(format!("its text is cut at {} KiB", PLAN_TEXT / 1024));
        }
        if !said.is_empty() {
            self.notice(
                NoticeLevel::Warning,
                format!("the agent's plan: {}", said.join("; ")),
            );
        }
    }

    /// The agent removed plan `id` (v1's `plan` with no entries removes
    /// the unnamed one): its `PlanRemoved` when the session holds it, and
    /// its dismissed record goes either way. One the session doesn't hold
    /// changes nothing else, as ACP asks.
    fn agent_removed_plan(&mut self, id: &str) {
        self.s.dismissed.remove(id);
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
        let ids: Vec<String> = self
            .s
            .transcript
            .plans()
            .iter()
            .map(|plan| plan.id.clone())
            .collect();
        for id in ids {
            self.emit(Event::PlanRemoved { id });
        }
    }

    /// Whether the agent replays a conversation whose updates aren't
    /// shown: its plans still apply (decision 11), its notices don't.
    fn muted(&self) -> bool {
        matches!(
            self.s.phase,
            Phase::Loading {
                replay: Replay::Muted { .. },
                ..
            }
        )
    }
}

/// How many bytes a plan takes of [`PLANS_LIMIT`]: its `Plan` event,
/// encoded.
pub(super) fn plan_len(plan: &Plan) -> usize {
    Event::Plan { plan: plan.clone() }.encoded_len()
}

/// `plan` as the session keeps it (decision 3), and how many items it was
/// sent with when it is a checklist: at most [`MAX_PLAN_ITEMS`] items, the
/// rest counted in `omitted`; every text cleaned, an item's cut at
/// [`PLAN_ITEM_TEXT`], a Markdown text at [`PLAN_TEXT`] with `cut`, a path
/// at [`MAX_PATH`] and an unknown status or priority's name at
/// [`MAX_PLAN_NAME`]. Each text is cut before it is cleaned, so a long one
/// costs only its bound, and again after.
pub(super) fn bounded(plan: Plan) -> (Plan, Option<usize>) {
    let Plan { id, body } = plan;
    match body {
        PlanBody::Items { items, omitted } => {
            let sent = items.len();
            let kept: Vec<PlanItem> = items
                .into_iter()
                .take(MAX_PLAN_ITEMS)
                .map(bounded_item)
                .collect();
            let omitted =
                omitted.saturating_add(u32::try_from(sent - kept.len()).unwrap_or(u32::MAX));
            let body = PlanBody::Items {
                items: kept,
                omitted,
            };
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
    let PlanItem {
        text,
        status,
        priority,
    } = item;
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
    use brindle_transcript::Continuation;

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
        PlanItem {
            text: text.into(),
            status,
            priority: Priority::Medium,
        }
    }

    fn checklist(id: &str, items: Vec<PlanItem>) -> Plan {
        Plan {
            id: id.into(),
            body: PlanBody::Items { items, omitted: 0 },
        }
    }

    fn three() -> [Value; 3] {
        [
            entry("Read the test", "in_progress", "medium"),
            entry("Fix it", "pending", "medium"),
            entry("Run the tests", "pending", "medium"),
        ]
    }

    fn ids(agent: &Agent) -> Vec<String> {
        agent
            .s
            .transcript()
            .plans()
            .iter()
            .map(|plan| plan.id.clone())
            .collect()
    }

    // --- 2.3: keeping, bounding and dismissing ----------------------------

    #[test]
    fn a_plan_is_kept_and_its_next_state_replaces_it() {
        let mut agent = Agent::ready();
        let out = agent.feed(&unnamed(&three()));
        assert_eq!(shape(&out.events), ["plan"]);
        let first = checklist(
            "",
            vec![
                item("Read the test", ItemStatus::InProgress),
                item("Fix it", ItemStatus::Pending),
                item("Run the tests", ItemStatus::Pending),
            ],
        );
        assert_eq!(agent.s.transcript().plans(), [first]);
        let out = agent.feed(&unnamed(&[
            entry("Read the test", "completed", "medium"),
            entry("Fix it", "in_progress", "medium"),
            entry("Run the tests", "pending", "medium"),
        ]));
        assert_eq!(shape(&out.events), ["plan"]);
        let plans = agent.s.transcript().plans();
        assert_eq!(plans.len(), 1, "one plan, replaced");
        let PlanBody::Items { items, .. } = &plans[0].body else {
            panic!("a checklist")
        };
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
        agent.feed(&markdown(
            "design",
            "# Migration\nMove it.",
            Some("/p/PLAN.md"),
        ));
        agent.feed(&named("b", &three()));
        assert_eq!(ids(&agent), ["a", "design", "b"]);
        // A plan sent again under its id as the other type replaces it in
        // place.
        agent.feed(&markdown("a", "now text", None));
        assert_eq!(ids(&agent), ["a", "design", "b"]);
        assert!(
            matches!(&agent.s.transcript().plans()[0].body, PlanBody::Markdown { text, path: None, cut: false } if text == "now text")
        );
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
        let entries: Vec<Value> = (0..300)
            .map(|n| entry(&format!("step {n}"), "pending", "low"))
            .collect();
        let out = agent.feed(&unnamed(&entries));
        assert_eq!(shape(&out.events), ["plan", "added notice"]);
        let PlanBody::Items { items, omitted } = &agent.s.transcript().plans()[0].body else {
            panic!()
        };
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
        let PlanBody::Items { items, .. } = &agent.s.transcript().plans()[0].body else {
            panic!()
        };
        let texts: Vec<&str> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(texts, ["one", "three"]);
        assert_eq!(
            agent.notices(),
            ["the agent's plan: 1 item couldn't be read"]
        );
    }

    #[test]
    fn texts_are_cleaned_and_bounded() {
        let mut agent = Agent::ready();
        let long = format!("{}é", "a".repeat(PLAN_ITEM_TEXT - 1));
        agent.feed(&unnamed(&[entry(
            &format!("bell\u{7}{long}"),
            "later",
            "urgent",
        )]));
        let PlanBody::Items { items, .. } = &agent.s.transcript().plans()[0].body else {
            panic!()
        };
        assert!(items[0].text.starts_with("bell\u{FFFD}"));
        assert!(items[0].text.len() <= PLAN_ITEM_TEXT);
        assert_eq!(
            items[0].status,
            ItemStatus::Other {
                name: "later".into()
            }
        );
        assert_eq!(
            items[0].priority,
            Priority::Other {
                name: "urgent".into()
            }
        );
        let text = "x".repeat(PLAN_TEXT + 10);
        agent.feed(&markdown("m", &text, Some(&"/p".repeat(MAX_PATH))));
        let plan = agent.s.transcript().plan("m").expect("kept");
        let PlanBody::Markdown { text, path, cut } = &plan.body else {
            panic!()
        };
        assert_eq!((text.len(), *cut), (PLAN_TEXT, true));
        assert!(path.as_ref().is_some_and(|path| path.len() == MAX_PATH));
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("the agent's plan: its text is cut at 64 KiB")
        );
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
        while agent
            .s
            .transcript()
            .plans()
            .iter()
            .map(plan_len)
            .sum::<usize>()
            + plan_len(&Plan {
                id: format!("m{n}"),
                body: PlanBody::Markdown {
                    text: text.clone(),
                    path: None,
                    cut: false,
                },
            })
            <= PLANS_LIMIT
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
        let out = agent.cmd(Command::DismissPlan {
            plan: Some(String::new()),
        });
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
            agent
                .cmd(Command::DismissPlan {
                    plan: Some("c".into())
                })
                .reply,
            Some(Err(Refused::NoSuchPlan {
                id: Some("c".into())
            }))
        );
        assert_eq!(
            Refused::NoSuchPlan {
                id: Some("c".into())
            }
            .to_string(),
            "the session has no plan \"c\""
        );
        assert_eq!(
            Refused::NoSuchPlan { id: None }.to_string(),
            "the session has no plan"
        );
        let out = agent.cmd(Command::DismissPlan { plan: None });
        assert_eq!(
            out.events,
            [
                Event::PlanRemoved { id: "a".into() },
                Event::PlanRemoved { id: "b".into() }
            ]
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
        agent.cmd(Command::DismissPlan {
            plan: Some("b".into()),
        });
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
                    agent.step(Input::Fault {
                        reason: "boom".into(),
                    });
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
        assert!(
            !out.events
                .iter()
                .any(|event| matches!(event, Event::PlanRemoved { .. }))
        );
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
        assert_eq!(
            shape(&out.events),
            ["conversation", "added notice", "agent ready"]
        );
        assert_eq!(
            agent.notices().last().map(String::as_str),
            Some("conversation continued; the agent's replay of 0 updates wasn't shown"),
            "plans aren't counted"
        );
        assert_eq!(ids(&agent), [""]);
        let PlanBody::Items { items, .. } = &agent.s.transcript().plans()[0].body else {
            panic!()
        };
        assert_eq!(
            items[0].status,
            ItemStatus::InProgress,
            "the last state replayed"
        );
    }

    #[test]
    fn a_muted_replays_plan_writes_no_notice() {
        let mut agent = Agent::ended();
        let id = agent.restart();
        agent.feed(&initialized(id, load_only()));
        let entries: Vec<Value> = (0..300)
            .map(|n| entry(&format!("s{n}"), "pending", "low"))
            .collect();
        let out = agent.feed(&unnamed(&entries));
        assert_eq!(shape(&out.events), ["plan"]);
        let out = agent.feed(&update(
            json!({"sessionUpdate": "plan_update", "plan": {"type": "graph", "planId": "g"}}),
        ));
        assert!(out.events.is_empty());
    }

    #[test]
    fn a_new_conversation_removes_the_plans_and_the_records() {
        // A choice of no conversation starts one with `session/new`.
        let mut agent = Agent::new();
        agent.s = AgentSession::choosing("/home/u/src".into(), "0.3.0".into());
        agent.step(Input::Spawned);
        agent.feed(&initialized(
            1,
            json!({"sessionCapabilities": {"list": {}}}),
        ));
        // An agent of the session sent plans before (the log holds them
        // from an earlier conversation of the zone).
        agent.feed(&named("old", &three()));
        assert_eq!(ids(&agent), ["old"]);
        agent
            .s
            .dismissed
            .insert("gone".into(), checklist("gone", Vec::new()));
        agent.cmd(Command::Choose { conversation: None });
        let id = agent.last("session/new")["id"].as_u64().expect("an id");
        let out = agent.feed(&result(id, json!({"sessionId": "s9"})));
        assert!(
            out.events
                .contains(&Event::PlanRemoved { id: "old".into() }),
            "{:?}",
            shape(&out.events)
        );
        assert!(agent.s.transcript().plans().is_empty());
        assert!(agent.s.dismissed.is_empty());
    }

    #[test]
    fn a_fresh_logs_load_keeps_the_plans_its_replay_brought() {
        let mut agent = Agent::new();
        agent.s = AgentSession::continuing(conversation_s1(Continuation::Load), "0.3.0".into());
        agent.step(Input::Spawned);
        agent.feed(&initialized(1, both()));
        agent.feed(&unnamed(&three()));
        let id = agent.last("session/load")["id"].as_u64().expect("an id");
        let out = agent.feed(&result(id, json!(null)));
        assert!(
            !out.events
                .iter()
                .any(|event| matches!(event, Event::PlanRemoved { .. }))
        );
        assert_eq!(ids(&agent), [""]);
    }

    #[test]
    fn bounded_counts_what_it_drops() {
        let items: Vec<PlanItem> = (0..MAX_PLAN_ITEMS + 2)
            .map(|n| item(&n.to_string(), ItemStatus::Pending))
            .collect();
        let (plan, sent) = bounded(checklist("x", items));
        assert_eq!(sent, Some(MAX_PLAN_ITEMS + 2));
        assert!(
            matches!(plan.body, PlanBody::Items { ref items, omitted: 2 } if items.len() == MAX_PLAN_ITEMS)
        );
        let (plan, sent) = bounded(Plan {
            id: "m".into(),
            body: PlanBody::Markdown {
                text: "é".repeat(PLAN_TEXT),
                path: None,
                cut: false,
            },
        });
        assert_eq!(sent, None);
        let PlanBody::Markdown { text, cut, .. } = plan.body else {
            panic!()
        };
        assert!(cut && text.len() <= PLAN_TEXT && text.chars().all(|c| c == 'é'));
    }
}
