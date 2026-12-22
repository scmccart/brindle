//! The ledger's totals for a span of days (OpenSpec change
//! `agents-usage-ledger`, design decision 11): what a `USAGE_LEDGER`
//! carries, by profile, agent and model, within [`MAX_USAGE_ROWS`] rows and
//! the bytes of a frame; the conversations active in the span and how each
//! profile's agent was last paid for (`agents-billing-plan`, decisions 4, 5
//! and 7); and a conversation's total cost, which its session is sent
//! (decision 6).

use std::cmp::Reverse;
use std::collections::BTreeMap;

use brindle_remote_protocol::client::{
    MAX_USAGE_CONVERSATIONS, MAX_USAGE_ROWS, UsageBilling, UsageConversation, UsageFigures, UsageLimits, UsageMore,
    UsagePlan, UsageRow,
};
use brindle_remote_protocol::serde_json;
use brindle_transcript::{Billing, SpentCost};

use super::fold::{Conversation, ConversationKey};
use super::{DayKey, Figure, Figures, Ledger, MAX_SPENT, Span, bounded};

/// The most bytes the rows of a reply take, encoded, with its conversations
/// and its plans; past it, the rest go in `more` as past
/// [`MAX_USAGE_ROWS`].
pub const ROWS_BUDGET: usize = 640 * 1024;

/// The most of [`ROWS_BUDGET`] the conversations of a reply take; the rest
/// are counted in `more_conversations`. A real one is under 1 KiB.
pub const CONVERSATIONS_BUDGET: usize = 128 * 1024;

/// The most of [`ROWS_BUDGET`] the plans of a reply take; past it, the
/// oldest reports are left out. A real one is under 256 bytes.
pub const PLANS_BUDGET: usize = 64 * 1024;

/// The most bytes the limits of a reply take, encoded; past it, the oldest
/// reports are left out.
pub const LIMITS_BUDGET: usize = 256 * 1024;

const _: () = assert!(
    ROWS_BUDGET + LIMITS_BUDGET + 64 * 1024 <= brindle_remote_protocol::MAX_FRAME_PAYLOAD_SIZE
);

/// What a `USAGE_LEDGER` answers but its request id and the shell's notes
/// (`kept_aside`, `unsaved`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Totals {
    pub rows: Vec<UsageRow>,
    pub limits: Vec<UsageLimits>,
    /// The conversations active in the span; for all time, those the
    /// ledger still follows.
    pub conversations: u32,
    pub more: Option<UsageMore>,
    /// Those conversations, newest first, when they were asked for.
    pub listed: Option<Vec<UsageConversation>>,
    /// How many `listed` left out.
    pub more_conversations: u32,
    pub plans: Vec<UsagePlan>,
}

/// Whether a query lists the conversations of its span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listing {
    Totals,
    WithConversations,
}

/// A totals row's group.
type Group = (Option<String>, String, Option<String>);

/// The bytes an entry, `encoded` on its own, takes in a list of a reply.
fn listed_len(encoded: serde_json::Result<Vec<u8>>) -> usize {
    encoded.map_or(usize::MAX, |encoded| encoded.len().saturating_add(1))
}

impl Ledger {
    /// The totals of the days `span` holds, or of all time (`Before` rows
    /// included) when it is open, by profile, agent and model, sorted so;
    /// the agents' limits and plans as last reported; and, `listing` them,
    /// the span's conversations.
    pub fn query(&self, span: Span, listing: Listing) -> Totals {
        let plans = self.plans_within_budget();
        let active: Vec<_> = self.conversations.iter().filter(|(_, conversation)| conversation.active_in(span)).collect();
        let conversations = u32::try_from(active.len()).unwrap_or(u32::MAX);
        let (listed, more_conversations) = match listing {
            Listing::Totals => (None, 0),
            Listing::WithConversations => {
                let listed = listed_within_budget(active);
                let shown = u32::try_from(listed.len()).unwrap_or(u32::MAX);
                (Some(listed), conversations.saturating_sub(shown))
            }
        };
        // Each within its own budget, so their sum is too.
        let taken = plans.iter().map(|plan| listed_len(serde_json::to_vec(plan))).sum::<usize>()
            + listed.iter().flatten().map(|listed| listed_len(serde_json::to_vec(listed))).sum::<usize>();
        let mut groups: BTreeMap<Group, (Option<(DayKey, String)>, Figures)> = BTreeMap::new();
        for (key, row) in &self.rows {
            if !span.counts(key.day) {
                continue;
            }
            let (title, figures) = groups
                .entry((key.profile.clone(), key.agent.clone(), key.model.clone()))
                .or_default();
            figures.merge(&row.figures);
            if let Some(newer) = &row.title
                && title.as_ref().is_none_or(|(day, _)| *day <= key.day)
            {
                *title = Some((key.day, newer.clone()));
            }
        }
        let mut rows = Vec::new();
        let mut spent = taken;
        let mut left = 0u32;
        let mut left_figures = Figures::default();
        for ((profile, agent, model), (title, figures)) in groups {
            let row = UsageRow {
                profile,
                agent,
                title: title.map(|(_, title)| title),
                model,
                figures: wire_figures(&figures),
            };
            let bytes = listed_len(serde_json::to_vec(&row));
            if left == 0 && rows.len() < MAX_USAGE_ROWS && spent + bytes <= ROWS_BUDGET {
                spent += bytes;
                rows.push(row);
            } else {
                left = left.saturating_add(1);
                left_figures.merge(&figures);
            }
        }
        let more = (left > 0).then(|| UsageMore { rows: left, figures: wire_figures(&left_figures) });
        Totals {
            rows,
            limits: self.limits_within_budget(),
            conversations,
            more,
            listed,
            more_conversations,
            plans,
        }
    }

    /// The total cost of `agent`'s conversation `session`, every agent
    /// process of it included (`agents-billing-plan`, decision 6): the
    /// billed costs, a subscription's, then those not known, each by
    /// currency, at most [`MAX_SPENT`]. Empty for a conversation the ledger
    /// doesn't follow, or one with no cost.
    pub fn conversation_cost(&self, agent: &str, session: &str) -> Vec<SpentCost> {
        let key = ConversationKey { agent: bounded(agent), session: bounded(session) };
        let Some(conversation) = self.conversations.get(&key) else {
            return Vec::new();
        };
        let totals = conversation.totals();
        let costs = totals.cost.iter().take(MAX_SPENT).map(|(billing, currency, nano)| SpentCost {
            billing,
            currency: currency.as_str().to_string(),
            nano: brindle_transcript::Nano::new(nano.get()),
        });
        costs.collect()
    }

    /// The plans kept, newest report first while they fit [`PLANS_BUDGET`],
    /// sorted by profile and agent.
    fn plans_within_budget(&self) -> Vec<UsagePlan> {
        let mut newest: Vec<_> = self.plans.iter().collect();
        newest.sort_by_key(|(_, plan)| Reverse(plan.reported_at));
        let mut spent = 0;
        let mut kept = Vec::new();
        for (key, plan) in newest {
            let entry = UsagePlan {
                profile: key.profile.clone(),
                agent: key.agent.clone(),
                billing: wire_billing(plan.billing),
                label: plan.label.clone(),
                plan: plan.plan.clone(),
                reported_at: plan.reported_at,
            };
            let bytes = listed_len(serde_json::to_vec(&entry));
            if bytes > PLANS_BUDGET - spent {
                break;
            }
            spent += bytes;
            kept.push(entry);
        }
        kept.sort_by(|a, b| (&a.profile, &a.agent).cmp(&(&b.profile, &b.agent)));
        kept
    }

    /// The agent whose limits the ledger last kept for `profile`, if any:
    /// the name a read of the profile's limits with no session is kept
    /// under (OpenSpec change `agents-usage-antigravity`, decision 5).
    pub fn limits_agent(&self, profile: &str) -> Option<String> {
        self.limits
            .iter()
            .filter(|(key, _)| key.profile.as_deref() == Some(profile))
            .max_by_key(|(_, limits)| limits.reported_at)
            .map(|(key, _)| key.agent.clone())
    }

    /// The limits kept, newest report first while they fit
    /// [`LIMITS_BUDGET`], sorted by profile and agent: what a `QUOTA`
    /// answers (OpenSpec change `agents-quota-status`, decision 7) and a
    /// `USAGE_LEDGER` carries, so either fits one frame.
    pub fn limits_within_budget(&self) -> Vec<UsageLimits> {
        let mut newest: Vec<_> = self.limits.iter().collect();
        newest.sort_by_key(|(_, limits)| Reverse(limits.reported_at));
        let mut spent = 0;
        let mut kept = Vec::new();
        for (key, limits) in newest {
            let entry = UsageLimits {
                profile: key.profile.clone(),
                agent: key.agent.clone(),
                source: limits.source.key().into(),
                reported_at: limits.reported_at,
                value: limits.value.clone(),
                failed: None,
            };
            let bytes = listed_len(serde_json::to_vec(&entry));
            if bytes > LIMITS_BUDGET - spent {
                continue;
            }
            spent += bytes;
            kept.push(entry);
        }
        kept.sort_by(|a, b| (&a.profile, &a.agent).cmp(&(&b.profile, &b.agent)));
        kept
    }
}

impl Conversation {
    /// Whether it was active in `span`: it last reported in it, or a figure
    /// it reported then still counts there. A total an agent repeats leaves
    /// no trace but the last day.
    fn active_in(&self, span: Span) -> bool {
        span == Span::default()
            || span.counts(DayKey::Day(self.last_day))
            || self.figures.values().flat_map(|owned| &owned.contributions).any(|contribution| span.counts(contribution.day))
    }

    /// Everything it counts for, all its agent processes together.
    fn totals(&self) -> Figures {
        let mut totals = Figures::default();
        for (figure, owned) in &self.figures {
            for contribution in &owned.contributions {
                totals.add(figure, contribution.billing, contribution.amount);
            }
        }
        totals
    }

    /// The model most of its tokens went to, else the one it last reported
    /// anything on.
    fn main_model(&self) -> Option<String> {
        let mut tokens: BTreeMap<&Option<String>, u64> = BTreeMap::new();
        for (figure, owned) in &self.figures {
            let counted = matches!(figure, Figure::Input | Figure::Output | Figure::CacheRead | Figure::CacheWrite);
            for contribution in owned.contributions.iter().filter(|_| counted) {
                let sum = tokens.entry(&contribution.model).or_default();
                *sum = sum.saturating_add(contribution.amount);
            }
        }
        let most = tokens.into_iter().max_by_key(|(_, sum)| *sum).map(|(model, _)| model.clone());
        most.unwrap_or_else(|| {
            let newest = self.figures.values().flat_map(|owned| &owned.contributions).max_by_key(|made| made.day);
            newest.and_then(|made| made.model.clone())
        })
    }
}

/// `active` as a reply lists them: the last active first, at most
/// [`MAX_USAGE_CONVERSATIONS`] while they fit [`CONVERSATIONS_BUDGET`].
fn listed_within_budget(mut active: Vec<(&ConversationKey, &Conversation)>) -> Vec<UsageConversation> {
    active.sort_by_key(|(_, conversation)| (Reverse(conversation.last_day), Reverse(conversation.first_day)));
    let mut spent = 0;
    let mut listed = Vec::new();
    for (key, conversation) in active.into_iter().take(MAX_USAGE_CONVERSATIONS) {
        let entry = UsageConversation {
            agent: key.agent.clone(),
            title: conversation.title.clone(),
            session: key.session.clone(),
            profile: conversation.profile.clone(),
            model: conversation.main_model(),
            first_day: conversation.first_day.number(),
            last_day: conversation.last_day.number(),
            figures: wire_figures(&conversation.totals()),
        };
        let bytes = listed_len(serde_json::to_vec(&entry));
        if bytes > CONVERSATIONS_BUDGET - spent {
            break;
        }
        spent += bytes;
        listed.push(entry);
    }
    listed
}

fn wire_billing(billing: Billing) -> UsageBilling {
    match billing {
        Billing::Billed => UsageBilling::Billed,
        Billing::Subscription => UsageBilling::Subscription,
        Billing::Unknown => UsageBilling::Unknown,
    }
}

/// The ledger's figures as the wire carries them: absent fields left out,
/// the costs by how they were paid for and by currency code, `cost` being
/// those of unknown payment.
pub fn wire_figures(figures: &Figures) -> UsageFigures {
    let costs = |billing| {
        let costs = figures.cost.of(billing);
        costs.iter().map(|(currency, nano)| (currency.as_str().to_string(), nano.get())).collect()
    };
    UsageFigures {
        input: figures.input,
        output: figures.output,
        cache_read: figures.cache_read,
        cache_write: figures.cache_write,
        thinking: figures.thinking,
        requests: figures.requests,
        turns: figures.turns,
        credits_nano: figures.credits_nano,
        premium_milli: figures.premium_milli,
        cost: costs(Billing::Unknown),
        billed: costs(Billing::Billed),
        subscription: costs(Billing::Subscription),
    }
}

#[cfg(test)]
mod tests {
    use super::super::fold::tests::{DAY, paid, report, tokens, usd};
    use super::super::{Day, Kind, LimitSource, LimitsReport, PlanReport, RunId, UsageReport, YearMonth};
    use super::*;

    /// The totals since a day, or for all time.
    fn since(ledger: &Ledger, since: Option<Day>) -> Totals {
        ledger.query(Span { since, until: None }, Listing::Totals)
    }

    /// The conversations of the days from `since` to `until`.
    fn listed(ledger: &Ledger, since: Option<Day>, until: Option<Day>) -> (Vec<UsageConversation>, u32) {
        let totals = ledger.query(Span { since, until }, Listing::WithConversations);
        let listed = totals.listed.expect("asked for");
        assert_eq!(totals.conversations as usize, listed.len() + totals.more_conversations as usize);
        (listed, totals.more_conversations)
    }

    fn usd_map(nano: u64) -> BTreeMap<String, u64> {
        BTreeMap::from([("USD".into(), nano)])
    }

    /// `agents-billing-plan` specs "Last month" and "A merged month".
    #[test]
    fn a_span_counts_its_days_and_whole_months_alone() {
        let mut ledger = Ledger::default();
        // 2026-10-31, 2026-11-01, 2026-11-30 and 2026-12-01.
        for (day, input) in [(20_757, 1), (20_758, 2), (20_787, 4), (20_788, 8)] {
            ledger.apply(report("s1", Kind::Turn, None, tokens(input, 0)), Day::new(day));
        }
        let month = DayKey::Month(YearMonth::new(2026, 7).unwrap());
        let merged = super::super::RowKey { day: month, profile: Some("Claude".into()), agent: "agent".into(), model: None };
        ledger.rows.insert(merged, super::super::fold::Row { title: None, figures: tokens(16, 0) });
        let input = |since: Option<u32>, until: Option<u32>| {
            let totals = ledger.query(Span { since: since.map(Day::new), until: until.map(Day::new) }, Listing::Totals);
            assert_eq!(totals.listed, None);
            totals.rows.first().and_then(|row| row.figures.input)
        };
        assert_eq!(input(Some(20_758), Some(20_787)), Some(2 + 4), "November");
        assert_eq!(input(Some(20_788), None), Some(8), "December so far");
        assert_eq!(input(None, None), Some(31));
        // 2026-07-01 is day 20635; 07-15 to 08-15 doesn't hold July whole.
        assert_eq!(input(Some(20_635), Some(20_665)), Some(16));
        assert_eq!(input(Some(20_649), Some(20_680)), None);
    }

    /// `agents-billing-plan` specs "Two conversations" and "A continued
    /// conversation": the last active first, each with its whole totals by
    /// how they were paid for, whatever the span.
    #[test]
    fn a_spans_conversations_are_listed_with_their_whole_totals() {
        let mut ledger = Ledger::default();
        // Continued in a new process: 0.30 then 0.12.
        ledger.apply(report("s1", Kind::Turn, Some("sonnet"), tokens(1000, 80)), Day::new(20_770));
        ledger.apply(report("s1", Kind::RunTotal(RunId(0)), Some("haiku"), paid(Billing::Billed, 300_000_000)), Day::new(20_770));
        ledger.apply(report("s1", Kind::RunTotal(RunId(1)), Some("haiku"), paid(Billing::Billed, 120_000_000)), DAY);
        ledger.apply(report("s2", Kind::RunTotal(RunId(2)), None, paid(Billing::Subscription, 100_000_000)), DAY.minus(1));
        ledger.name_conversation("agent", "s1", Some("Fix the parser"));
        let (december, more) = listed(&ledger, Some(Day::new(20_788)), None);
        assert_eq!((december.len(), more), (2, 0));
        let first = &december[0];
        assert_eq!((first.session.as_str(), first.title.as_deref()), ("s1", Some("Fix the parser")));
        assert_eq!((first.profile.as_deref(), first.model.as_deref()), (Some("Claude"), Some("sonnet")), "most of its tokens");
        assert_eq!((first.first_day, first.last_day), (20_770, 20_800));
        assert_eq!((first.figures.input, first.figures.billed.clone()), (Some(1000), usd_map(420_000_000)));
        assert!(first.figures.cost.is_empty() && first.figures.subscription.is_empty());
        let second = &december[1];
        assert_eq!((second.session.as_str(), second.title.as_deref(), second.model.as_deref()), ("s2", None, None));
        assert_eq!(second.figures.subscription, usd_map(100_000_000));
        // Active in November too, though it went on after; the other wasn't.
        let (november, _) = listed(&ledger, Some(Day::new(20_758)), Some(Day::new(20_787)));
        assert_eq!(november.iter().map(|listed| listed.session.as_str()).collect::<Vec<_>>(), ["s1"]);
        assert_eq!(november[0].figures.billed, usd_map(420_000_000));
        assert!(listed(&ledger, Some(Day::new(20_801)), None).0.is_empty());
        assert_eq!(listed(&ledger, None, None).0.len(), 2);
    }

    /// Spec "Many conversations".
    #[test]
    fn past_fifty_conversations_the_rest_are_counted() {
        let mut ledger = Ledger::default();
        for n in 0..60 {
            ledger.apply(report(&format!("s{n:02}"), Kind::Turn, None, tokens(1, 0)), DAY.minus(n));
        }
        let (newest, more) = listed(&ledger, None, None);
        assert_eq!((newest.len(), more), (50, 10));
        assert_eq!((newest[0].session.as_str(), newest[49].session.as_str()), ("s00", "s49"));
    }

    /// Task 2.5: a conversation's total through its processes, and by how
    /// each part was paid for.
    #[test]
    fn a_conversations_cost_is_every_process_of_it() {
        let mut ledger = Ledger::default();
        let cost = |ledger: &Ledger| -> Vec<(Billing, String, u64)> {
            ledger.conversation_cost("agent", "s1").into_iter().map(|cost| (cost.billing, cost.currency, cost.nano.get())).collect()
        };
        ledger.apply(report("s1", Kind::Turn, None, tokens(5, 1)), DAY);
        assert!(cost(&ledger).is_empty(), "no cost");
        ledger.apply(report("s1", Kind::RunTotal(RunId(0)), None, paid(Billing::Billed, 300_000_000)), DAY.minus(1));
        ledger.apply(report("s1", Kind::RunTotal(RunId(1)), None, paid(Billing::Billed, 120_000_000)), DAY);
        ledger.apply(report("s2", Kind::RunTotal(RunId(2)), None, paid(Billing::Billed, 1)), DAY);
        assert_eq!(cost(&ledger), [(Billing::Billed, "USD".into(), 420_000_000)]);
        // Mixed: billed, a subscription's, then unknown, by currency.
        ledger.apply(report("s1", Kind::RunTotal(RunId(3)), None, usd(7)), DAY);
        ledger.apply(report("s1", Kind::RunTotal(RunId(4)), None, paid(Billing::Subscription, 9)), DAY);
        let eur = Figures { cost: super::super::Costs::one(Billing::Billed, "EUR", 2), ..Figures::default() };
        ledger.apply(report("s1", Kind::RunTotal(RunId(4)), None, eur), DAY);
        assert_eq!(
            cost(&ledger),
            [
                (Billing::Billed, "EUR".into(), 2),
                (Billing::Billed, "USD".into(), 420_000_000),
                (Billing::Subscription, "USD".into(), 9),
                (Billing::Unknown, "USD".into(), 7),
            ]
        );
        assert!(ledger.conversation_cost("other", "s1").is_empty());
        // Codes made up without end stay within the bound.
        for n in 0..100 {
            let made_up = Figures { cost: super::super::Costs::one(Billing::Unknown, &format!("X{n}"), 1), ..Figures::default() };
            ledger.apply(report("s1", Kind::RunTotal(RunId(4)), None, made_up), DAY);
        }
        assert_eq!(cost(&ledger).len(), MAX_SPENT);
    }

    /// The largest reply, every list at its bound with texts that escape to
    /// twice their bytes: within what a frame leaves the rows.
    #[test]
    fn the_largest_reply_stays_within_its_budget() {
        let mut ledger = Ledger::default();
        let long = |n: usize| format!("{n:05}{}", "\"".repeat(super::super::MAX_TEXT));
        for n in 0..MAX_USAGE_ROWS {
            let UsageReport::Figures(mut made) = report(&long(n), Kind::RunTotal(RunId(n as u64)), Some(&long(n)), paid(Billing::Billed, u64::MAX)) else {
                unreachable!()
            };
            made.conversation.agent = long(n % 7);
            made.profile = Some(long(n));
            ledger.apply(UsageReport::Figures(made), DAY);
            ledger.name_conversation(&long(n % 7), &long(n), Some(&long(n)));
            ledger.apply(
                UsageReport::Plan(PlanReport {
                    profile: Some(long(n)),
                    agent: long(n),
                    billing: Billing::Subscription,
                    label: Some(long(n)),
                    plan: Some(long(n)),
                    reported_at: n as u64,
                }),
                DAY,
            );
        }
        let totals = ledger.query(Span::default(), Listing::WithConversations);
        let shown = totals.listed.as_ref().map_or(0, Vec::len);
        assert!(shown > 0 && !totals.plans.is_empty() && !totals.rows.is_empty(), "{shown}");
        assert_eq!(shown + totals.more_conversations as usize, MAX_USAGE_ROWS);
        assert_eq!(totals.plans.last().map(|plan| plan.reported_at), Some(MAX_USAGE_ROWS as u64 - 1), "the newest");
        let len = |encoded: serde_json::Result<Vec<u8>>| encoded.unwrap().len();
        let all = len(serde_json::to_vec(&totals.rows)) + len(serde_json::to_vec(&totals.listed)) + len(serde_json::to_vec(&totals.plans));
        assert!(all <= ROWS_BUDGET + 8, "{all}");
    }

    /// Spec "Seven days": the rows of the days since `since`, summed.
    #[test]
    fn the_totals_are_the_rows_since_the_day() {
        let mut ledger = Ledger::default();
        ledger.apply(report("s1", Kind::Turn, Some("m"), tokens(10, 1)), DAY.minus(7));
        ledger.apply(report("s1", Kind::Turn, Some("m"), tokens(20, 2)), DAY.minus(6));
        ledger.apply(report("s1", Kind::Turn, Some("m"), tokens(30, 3)), DAY);
        ledger.apply(report("s2", Kind::RunTotal(RunId(0)), None, usd(5)), DAY);
        let week = since(&ledger,Some(DAY.minus(6)));
        assert_eq!(week.rows.len(), 2);
        // No model sorts first.
        assert_eq!(week.rows[0].model, None);
        assert_eq!(week.rows[0].figures.cost, BTreeMap::from([("USD".into(), 5)]));
        assert_eq!(week.rows[1].model.as_deref(), Some("m"));
        assert_eq!((week.rows[1].figures.input, week.rows[1].figures.output), (Some(50), Some(5)));
        assert_eq!(week.rows[1].figures.cache_read, None);
        assert_eq!((week.rows[1].profile.as_deref(), week.rows[1].agent.as_str()), (Some("Claude"), "agent"));
        assert_eq!(week.conversations, 2);
        assert_eq!(week.more, None);
        let all = since(&ledger,None);
        assert_eq!(all.rows[1].figures.input, Some(60));
        let today = since(&ledger,Some(DAY));
        assert_eq!(today.rows[1].figures.input, Some(30));
        assert_eq!(since(&ledger,Some(Day::new(DAY.number() + 1))), Totals::default());
    }

    #[test]
    fn rows_merged_before_count_only_for_all_time() {
        let mut ledger = Ledger::default();
        let key = super::super::RowKey { day: DayKey::Before, profile: None, agent: "a".into(), model: None };
        ledger.rows.insert(key, super::super::fold::Row { title: Some("A".into()), figures: tokens(7, 0) });
        assert_eq!(since(&ledger,None).rows[0].figures.input, Some(7));
        assert_eq!(since(&ledger,None).rows[0].title.as_deref(), Some("A"));
        assert!(since(&ledger,Some(Day::new(0))).rows.is_empty());
    }

    #[test]
    fn past_the_row_bound_more_sums_the_rest() {
        let mut ledger = Ledger::default();
        for model in 0..MAX_USAGE_ROWS + 3 {
            ledger.apply(report("s1", Kind::Turn, Some(&format!("m{model:05}")), tokens(1, 0)), DAY);
        }
        let totals = since(&ledger,None);
        assert_eq!(totals.rows.len(), MAX_USAGE_ROWS);
        assert_eq!(totals.rows.last().and_then(|row| row.model.as_deref()), Some("m02047"));
        let more = totals.more.unwrap();
        assert_eq!((more.rows, more.figures.input), (3, Some(3)));
        // The sum stays whole.
        let shown: u64 = totals.rows.iter().filter_map(|row| row.figures.input).sum();
        assert_eq!(shown + 3, MAX_USAGE_ROWS as u64 + 3);
    }

    #[test]
    fn the_rows_stay_within_their_bytes() {
        let mut ledger = Ledger::default();
        for model in 0..MAX_USAGE_ROWS {
            let long = format!("{model:05}{}", "m".repeat(super::super::MAX_TEXT));
            let figures = super::super::Figures {
                input: Some(u64::MAX),
                output: Some(u64::MAX),
                cache_read: Some(u64::MAX),
                ..usd(u64::MAX)
            };
            ledger.apply(report("s1", Kind::Turn, Some(&long), figures), DAY);
        }
        let totals = since(&ledger,None);
        let bytes = serde_json::to_vec(&totals.rows).unwrap().len();
        assert!(bytes <= ROWS_BUDGET, "{bytes}");
        assert!(totals.more.is_some_and(|more| more.rows as usize + totals.rows.len() == MAX_USAGE_ROWS));
    }

    #[test]
    fn a_profiles_limits_agent_is_the_one_last_kept() {
        let mut ledger = Ledger::default();
        let limits = |agent: &str, at| {
            UsageReport::Limits(LimitsReport {
                profile: Some("Antigravity".into()),
                agent: agent.into(),
                source: LimitSource::Quota,
                value: serde_json::json!({}),
                reported_at: at,
            })
        };
        assert_eq!(ledger.limits_agent("Antigravity"), None);
        ledger.apply(limits("old", 1), DAY);
        ledger.apply(limits("Antigravity ACP Server", 5), DAY);
        assert_eq!(ledger.limits_agent("Antigravity").as_deref(), Some("Antigravity ACP Server"));
        assert_eq!(ledger.limits_agent("Codex"), None);
    }

    #[test]
    fn limits_are_answered_as_reported_newest_first_within_their_bytes() {
        let mut ledger = Ledger::default();
        for n in 0..200u64 {
            ledger.apply(
                UsageReport::Limits(LimitsReport {
                    profile: None,
                    agent: format!("agent-{n:03}"),
                    source: LimitSource::Codex,
                    value: serde_json::json!({"pad": "x".repeat(3000)}),
                    reported_at: n,
                }),
                DAY,
            );
        }
        let limits = since(&ledger,None).limits;
        let bytes = serde_json::to_vec(&limits).unwrap().len();
        assert!(bytes <= LIMITS_BUDGET && limits.len() < 200, "{bytes} {}", limits.len());
        assert_eq!(limits.last().map(|limits| limits.agent.as_str()), Some("agent-199"));
        assert!(limits.iter().all(|limits| limits.source == "codex"));
        assert!(limits.windows(2).all(|pair| pair[0].agent < pair[1].agent));
    }
}
