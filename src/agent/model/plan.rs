//! The agent's plans in its zone (OpenSpec change `agents-plans`,
//! decisions 5 and 6): each plan's summary line, its items or text
//! rendered as agent messages are, and whether the plans show open.
//!
//! Pure: the plans in, what the block draws out. The parts are built when
//! the plans change, at absorb, never in `render` (`process R14`).

use std::sync::Arc;

use brindle_ui::{Inline, PlanStatus, RichBlock};

use crate::agent::markdown::{self, Part};
use crate::agent::tool::Shown;
use crate::agent::transcript::{ItemStatus, Plan, PlanBody, Priority};

use super::ChatModel;

/// A plan's closed line: how far a checklist has got, or a text's title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Summary {
    /// `done` of `total` items completed, and the text of the first item
    /// in progress, else of the first pending one.
    Items {
        done: usize,
        total: usize,
        current: Option<String>,
    },
    /// A Markdown plan's first heading, else its first line.
    Markdown { title: String },
}

fn items_summary(plan: &Plan) -> Summary {
    let PlanBody::Items { items, .. } = &plan.body else {
        return Summary::Items {
            done: 0,
            total: 0,
            current: None,
        };
    };
    let done = items
        .iter()
        .filter(|item| item.status == ItemStatus::Completed)
        .count();
    let first = |status: ItemStatus| items.iter().find(|item| item.status == status);
    let current = first(ItemStatus::InProgress)
        .or_else(|| first(ItemStatus::Pending))
        .map(|item| item.text.clone());
    Summary::Items {
        done,
        total: items.len(),
        current,
    }
}

impl Summary {
    /// The plan's trace line (`agents-ui-ai-elements` decision 5): its
    /// title, `Plan: ` and the current step, `Plan` alone without one, or
    /// a Markdown plan's title (`Plan` for an empty one); and a checklist's
    /// count, `3 of 7 done`.
    pub fn line(&self) -> (String, Option<String>) {
        match self {
            Summary::Items {
                done,
                total,
                current,
            } => {
                let title = current
                    .as_ref()
                    .map_or_else(|| "Plan".to_string(), |step| format!("Plan: {step}"));
                (title, Some(format!("{done} of {total} done")))
            }
            Summary::Markdown { title } if title.is_empty() => ("Plan".to_string(), None),
            Summary::Markdown { title } => (title.clone(), None),
        }
    }
}

/// The first heading's text among `parts`, else `text`'s first line that
/// isn't blank, trimmed; empty for a text of blank lines.
fn title_of(text: &str, parts: &[Part]) -> String {
    let heading = parts.iter().find_map(|part| match part.block.as_ref() {
        RichBlock::Heading { text, .. } => Some(text.text().trim().to_string()),
        RichBlock::Paragraph(_)
        | RichBlock::Code(_)
        | RichBlock::List { .. }
        | RichBlock::Quote(_)
        | RichBlock::Table(_)
        | RichBlock::Rule => None,
    });
    heading
        .filter(|heading| !heading.is_empty())
        .unwrap_or_else(|| {
            text.lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .unwrap_or_default()
                .to_string()
        })
}

/// `text` rendered, and whether the renderer panicked, when it is one
/// plain paragraph instead (design.md decision 8). Whole
/// ([`markdown::render_whole`]): a plan's parts are drawn in one
/// response, not as list items of their own, so a long table or list
/// isn't split (OpenSpec change `agents-markdown-long-blocks`).
fn rendered(text: &str) -> (Vec<Part>, bool) {
    match std::panic::catch_unwind(|| markdown::render_whole(text)) {
        Ok(parts) => (parts, false),
        Err(_) => {
            let block = RichBlock::Paragraph(Inline::plain(text.to_string()));
            (
                vec![Part {
                    range: 0..text.len(),
                    block: Arc::new(block),
                    continues: false,
                }],
                true,
            )
        }
    }
}

/// The mark an item of `status` gets: a status Brindle doesn't know is
/// drawn as a pending one, not done (its name is in the dump).
pub fn plan_status(status: &ItemStatus) -> PlanStatus {
    match status {
        ItemStatus::Pending | ItemStatus::Other { .. } => PlanStatus::Pending,
        ItemStatus::InProgress => PlanStatus::InProgress,
        ItemStatus::Completed => PlanStatus::Completed,
        ItemStatus::Cancelled => PlanStatus::Cancelled,
    }
}

/// The line under an open plan's content for what its bounds left out:
/// items past the count, or a text's cut end.
pub fn left_out(parts: &PlanParts) -> Option<String> {
    match parts {
        PlanParts::Items { omitted: 0, .. } | PlanParts::Markdown { cut: false, .. } => None,
        PlanParts::Items { omitted: 1, .. } => Some("1 more item not shown".into()),
        PlanParts::Items { omitted, .. } => Some(format!("{omitted} more items not shown")),
        PlanParts::Markdown { cut: true, .. } => Some("The rest of the plan wasn't kept".into()),
    }
}

/// One item as the open block draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownItem {
    pub status: ItemStatus,
    pub priority: Priority,
    /// The item's text rendered.
    pub parts: Vec<Part>,
}

/// What the open block draws for a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanParts {
    /// The items in the agent's order, and how many its bound left out.
    Items { items: Vec<ShownItem>, omitted: u32 },
    /// The text rendered, its file's path, and whether its end was cut.
    Markdown {
        parts: Vec<Part>,
        path: Option<String>,
        cut: bool,
    },
}

/// A plan as the zone holds it: the plan, its summary and its parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownPlan {
    pub plan: Plan,
    pub summary: Summary,
    pub parts: PlanParts,
}

impl ShownPlan {
    /// `plan`'s summary and parts, and whether a render panicked.
    fn build(plan: &Plan) -> (Self, bool) {
        let (summary, parts, failed) = match &plan.body {
            PlanBody::Items { items, omitted } => {
                let mut failed = false;
                let items = items
                    .iter()
                    .map(|item| {
                        let (parts, panicked) = rendered(&item.text);
                        failed |= panicked;
                        ShownItem {
                            status: item.status.clone(),
                            priority: item.priority.clone(),
                            parts,
                        }
                    })
                    .collect();
                (
                    items_summary(plan),
                    PlanParts::Items {
                        items,
                        omitted: *omitted,
                    },
                    failed,
                )
            }
            PlanBody::Markdown { text, path, cut } => {
                let (parts, failed) = rendered(text);
                let summary = Summary::Markdown {
                    title: title_of(text, &parts),
                };
                (
                    summary,
                    PlanParts::Markdown {
                        parts,
                        path: path.clone(),
                        cut: *cut,
                    },
                    failed,
                )
            }
        };
        (
            Self {
                plan: plan.clone(),
                summary,
                parts,
            },
            failed,
        )
    }

    /// The plan's id: empty for ACP v1's unnamed plan.
    pub fn id(&self) -> &str {
        &self.plan.id
    }
}

/// The zone's plans and whether they show open (decision 5): from
/// `[agent] plan_details` until the user opens or closes them, then as the
/// user left them until the zone closes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plans {
    shown: Vec<ShownPlan>,
    policy: Option<Shown>,
    by_hand: Option<Shown>,
}

impl Plans {
    /// Takes the session's plans, in the order they were first set; a
    /// plan that didn't change keeps its parts. Gives whether anything
    /// changed, and whether a render panicked.
    pub fn set(&mut self, plans: &[Plan]) -> (bool, bool) {
        if self.shown.len() == plans.len()
            && self
                .shown
                .iter()
                .zip(plans)
                .all(|(shown, plan)| shown.plan == *plan)
        {
            return (false, false);
        }
        let mut failed = false;
        let mut old = std::mem::take(&mut self.shown);
        self.shown = plans
            .iter()
            .map(
                |plan| match old.iter().position(|shown| shown.plan == *plan) {
                    Some(at) => old.swap_remove(at),
                    None => {
                        let (shown, panicked) = ShownPlan::build(plan);
                        failed |= panicked;
                        shown
                    }
                },
            )
            .collect();
        (true, failed)
    }

    pub fn plans(&self) -> &[ShownPlan] {
        &self.shown
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }

    /// Whether the plans show their items or text.
    pub fn open(&self) -> bool {
        matches!(
            self.by_hand.or(self.policy).unwrap_or(Shown::Closed),
            Shown::Open
        )
    }

    /// A press on a plan's line, or `toggle_agent_plan`: the plans open or
    /// close, as the user's choice. Nothing without a plan.
    pub fn toggle(&mut self) -> bool {
        if self.shown.is_empty() {
            return false;
        }
        self.by_hand = Some(if self.open() {
            Shown::Closed
        } else {
            Shown::Open
        });
        true
    }

    /// The policy from the settings: gives whether the block shows
    /// otherwise now (a zone the user opened or closed by hand stays).
    pub fn set_policy(&mut self, policy: Shown) -> bool {
        let was = self.open();
        self.policy = Some(policy);
        was != self.open() && !self.shown.is_empty()
    }
}

impl ChatModel {
    /// The zone's plans (the block above the prompt input).
    pub fn plans(&self) -> &Plans {
        &self.plans
    }

    /// `toggle_agent_plan`, or a press on a plan's line: whether the block
    /// changed.
    pub fn toggle_plan(&mut self) -> bool {
        self.plans.toggle()
    }

    /// `[agent] plan_details` from the settings: whether the block changed.
    pub fn set_plan_policy(&mut self, policy: Shown) -> bool {
        self.plans.set_policy(policy)
    }

    /// Takes the transcript's plans at absorb (decision 12): whether the
    /// block changed. A render panic is logged once, as a message's is.
    pub(super) fn take_plans(&mut self, plans: &[Plan]) -> bool {
        let (changed, failed) = self.plans.set(plans);
        if failed && !self.render_failed {
            self.render_failed = true;
            log::warn!("an agent plan's Markdown failed to render; it is shown as plain text");
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::transcript::PlanItem;

    /// The summary line of `plan`, as the zone builds it.
    fn plan_summary(plan: &Plan) -> Summary {
        ShownPlan::build(plan).0.summary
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

    fn markdown_plan(id: &str, text: &str) -> Plan {
        Plan {
            id: id.into(),
            body: PlanBody::Markdown {
                text: text.into(),
                path: None,
                cut: false,
            },
        }
    }

    /// Each status its own mark, an unknown one not done; the line for
    /// what the bounds left out.
    #[test]
    fn each_status_gets_its_mark_and_what_was_left_out_is_said() {
        let marks = [
            ItemStatus::Pending,
            ItemStatus::InProgress,
            ItemStatus::Completed,
            ItemStatus::Cancelled,
            ItemStatus::Other {
                name: "blocked".into(),
            },
        ]
        .map(|status| plan_status(&status));
        use PlanStatus::{Cancelled, Completed, InProgress, Pending};
        assert_eq!(marks, [Pending, InProgress, Completed, Cancelled, Pending]);
        let items = |omitted| PlanParts::Items {
            items: Vec::new(),
            omitted,
        };
        let text = |cut| PlanParts::Markdown {
            parts: Vec::new(),
            path: None,
            cut,
        };
        assert_eq!(left_out(&items(0)), None);
        assert_eq!(
            left_out(&items(1)).as_deref(),
            Some("1 more item not shown")
        );
        assert_eq!(
            left_out(&items(12)).as_deref(),
            Some("12 more items not shown")
        );
        assert_eq!(left_out(&text(false)), None);
        assert_eq!(
            left_out(&text(true)).as_deref(),
            Some("The rest of the plan wasn't kept")
        );
    }

    fn summary(done: usize, total: usize, current: Option<&str>) -> Summary {
        Summary::Items {
            done,
            total,
            current: current.map(str::to_owned),
        }
    }

    /// Decision 5's plan line: `Plan: Run the tests` and `3 of 7 done`.
    #[test]
    fn a_plans_line_reads_its_step_and_count() {
        let line = |summary: Summary| summary.line();
        assert_eq!(
            line(summary(3, 7, Some("Run the tests"))),
            (
                "Plan: Run the tests".to_string(),
                Some("3 of 7 done".to_string())
            )
        );
        assert_eq!(
            line(summary(7, 7, None)),
            ("Plan".to_string(), Some("7 of 7 done".to_string()))
        );
        assert_eq!(
            line(Summary::Markdown {
                title: "Fix it".into()
            }),
            ("Fix it".to_string(), None)
        );
        assert_eq!(
            line(Summary::Markdown {
                title: String::new()
            }),
            ("Plan".to_string(), None)
        );
    }

    #[test]
    fn a_checklists_summary_counts_the_completed_and_names_the_current_step() {
        let seven: Vec<PlanItem> = (0..7)
            .map(|n| match n {
                0..=2 => item(&format!("step {n}"), ItemStatus::Completed),
                3 => item("Run the tests", ItemStatus::InProgress),
                4 => item("Fix the lint", ItemStatus::InProgress),
                _ => item(&format!("step {n}"), ItemStatus::Pending),
            })
            .collect();
        assert_eq!(
            plan_summary(&checklist("", seven)),
            summary(3, 7, Some("Run the tests"))
        );
        // With none in progress, the first pending one.
        let pending = vec![
            item("Read", ItemStatus::Completed),
            item("Cancelled", ItemStatus::Cancelled),
            item("Write", ItemStatus::Pending),
            item("Ship", ItemStatus::Pending),
        ];
        assert_eq!(
            plan_summary(&checklist("", pending)),
            summary(1, 4, Some("Write"))
        );
        // All completed: no current step; cancelled and other statuses
        // aren't completed.
        let done = vec![
            item("Read", ItemStatus::Completed),
            item("Write", ItemStatus::Completed),
        ];
        assert_eq!(plan_summary(&checklist("", done)), summary(2, 2, None));
        let other = vec![item(
            "Read",
            ItemStatus::Other {
                name: "blocked".into(),
            },
        )];
        assert_eq!(plan_summary(&checklist("", other)), summary(0, 1, None));
        assert_eq!(
            plan_summary(&checklist("", Vec::new())),
            summary(0, 0, None)
        );
    }

    #[test]
    fn a_markdown_plans_summary_is_its_first_heading_else_its_first_line() {
        let title = |text: &str| plan_summary(&markdown_plan("design", text));
        let named = |title: &str| Summary::Markdown {
            title: title.into(),
        };
        assert_eq!(
            title("Intro line\n\n# Migration\n\n## Steps"),
            named("Migration")
        );
        assert_eq!(
            title("Migration plan\n==============\n\ntext"),
            named("Migration plan")
        );
        assert_eq!(title("\n\n  First line  \nsecond"), named("First line"));
        assert_eq!(title("- a list item\n- another"), named("- a list item"));
        assert_eq!(title(""), named(""));
        assert_eq!(title("#\n\nAfter an empty heading"), named("#"));
    }

    #[test]
    fn the_parts_render_each_items_text_and_a_texts_blocks_with_its_path() {
        let mut plans = Plans::default();
        let items = vec![
            PlanItem {
                text: "Fix `main`".into(),
                status: ItemStatus::InProgress,
                priority: Priority::High,
            },
            item("Ship", ItemStatus::Pending),
        ];
        let text = Plan {
            id: "design".into(),
            body: PlanBody::Markdown {
                text: "# Migration\n\nMove it.".into(),
                path: Some("/p/PLAN.md".into()),
                cut: true,
            },
        };
        let mut list = checklist("", items);
        if let PlanBody::Items { omitted, .. } = &mut list.body {
            *omitted = 3;
        }
        assert_eq!(plans.set(&[list, text]), (true, false));
        let [first, second] = plans.plans() else {
            panic!("two plans")
        };
        let PlanParts::Items { items, omitted: 3 } = &first.parts else {
            panic!("{:?}", first.parts)
        };
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].priority, Priority::High);
        assert_eq!(markdown::shown_text(&items[0].parts[0].block), "Fix main");
        let PlanParts::Markdown {
            parts,
            path: Some(path),
            cut: true,
        } = &second.parts
        else {
            panic!("{:?}", second.parts)
        };
        assert_eq!((parts.len(), path.as_str()), (2, "/p/PLAN.md"));
        assert_eq!(markdown::kind_word(&parts[0].block), "heading:1");
        assert_eq!(second.id(), "design");
    }

    /// A plan's long table stays one part: the plan draws its parts in one
    /// response, so pieces would gain nothing (OpenSpec change
    /// `agents-markdown-long-blocks`).
    #[test]
    fn a_plans_long_table_is_one_part() {
        let rows: String = (1..=120)
            .map(|row| format!("| {row} | v{row} |\n"))
            .collect();
        let text = format!("| N | Value |\n| --- | --- |\n{rows}");
        let mut plans = Plans::default();
        plans.set(&[markdown_plan("long", &text)]);
        let [plan] = plans.plans() else {
            panic!("one plan")
        };
        let PlanParts::Markdown { parts, .. } = &plan.parts else {
            panic!("{:?}", plan.parts)
        };
        assert_eq!(parts.len(), 1);
        assert!(!parts[0].continues);
        assert_eq!(markdown::kind_word(&parts[0].block), "table");
    }

    #[test]
    fn setting_the_same_plans_changes_nothing_and_an_unchanged_plan_keeps_its_parts() {
        let mut plans = Plans::default();
        let a = checklist("a", vec![item("one", ItemStatus::Pending)]);
        let b = markdown_plan("b", "# B");
        assert_eq!(plans.set(&[a.clone(), b.clone()]), (true, false));
        assert_eq!(plans.set(&[a.clone(), b.clone()]), (false, false));
        let moved = checklist("a", vec![item("one", ItemStatus::Completed)]);
        assert_eq!(plans.set(&[moved.clone(), b.clone()]), (true, false));
        assert_eq!(plans.plans()[0].summary, summary(1, 1, None));
        assert_eq!(plans.plans()[1].plan, b);
        assert_eq!(plans.set(&[b]), (true, false));
        assert_eq!(plans.plans().len(), 1);
        assert_eq!(plans.set(&[]), (true, false));
        assert!(plans.is_empty());
    }

    #[test]
    fn plans_start_closed_and_a_toggle_outlives_an_update_and_a_policy_change() {
        let mut plans = Plans::default();
        assert!(!plans.toggle(), "nothing to open without a plan");
        assert!(!plans.open());
        plans.set(&[checklist("", vec![item("one", ItemStatus::InProgress)])]);
        assert!(!plans.open(), "closed by default");
        assert!(plans.toggle());
        assert!(plans.open());
        // The agent moves its plan on: still open.
        plans.set(&[checklist("", vec![item("one", ItemStatus::Completed)])]);
        assert!(plans.open());
        // A policy change leaves a zone opened or closed by hand as it is.
        assert!(!plans.set_policy(Shown::Closed));
        assert!(plans.open());
        assert!(plans.toggle());
        assert!(!plans.set_policy(Shown::Open));
        assert!(!plans.open());
    }

    /// Task 4.2: a live `Plan` and a replay holding plans reach the zone at
    /// absorb; an absorb with no plan event leaves the block as it was.
    #[test]
    fn the_zone_takes_the_plans_from_a_live_event_and_a_replay() {
        use super::super::harness::*;
        use crate::agent::transcript::Event;
        let mut zone = Zone::ready();
        let one = checklist("", vec![item("one", ItemStatus::InProgress)]);
        let absorbed = zone.feed(&[Event::Plan { plan: one.clone() }]);
        assert!(absorbed.plans_changed);
        assert_eq!(zone.model.plans().plans()[0].plan, one);
        let absorbed = zone.feed(&[added(1, user("hi"))]);
        assert!(!absorbed.plans_changed);
        assert_eq!(zone.model.plans().plans().len(), 1);
        // A reconnect's replay holds the plans the session has now.
        let text = markdown_plan("design", "# D");
        let absorbed = zone.replay(&[ready(), Event::Plan { plan: text.clone() }]);
        assert!(absorbed.plans_changed);
        let ids: Vec<&str> = zone
            .model
            .plans()
            .plans()
            .iter()
            .map(ShownPlan::id)
            .collect();
        assert_eq!(ids, ["design"]);
        zone.feed(&[Event::PlanRemoved {
            id: "design".into(),
        }]);
        assert!(zone.model.plans().is_empty());
    }

    #[test]
    fn an_untouched_zone_follows_the_policy() {
        let mut plans = Plans::default();
        // Before any plan, a policy changes nothing drawn, and then holds.
        assert!(!plans.set_policy(Shown::Open));
        plans.set(&[markdown_plan("design", "# D")]);
        assert!(plans.open());
        assert!(plans.set_policy(Shown::Closed));
        assert!(!plans.open());
        assert!(!plans.set_policy(Shown::Closed), "unchanged");
        assert!(plans.set_policy(Shown::Open));
        assert!(plans.open());
    }
}
