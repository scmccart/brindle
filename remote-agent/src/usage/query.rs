//! The ledger's totals since a day (OpenSpec change `agents-usage-ledger`,
//! design decision 11): what a `USAGE_LEDGER` carries, by profile, agent
//! and model, within [`MAX_USAGE_ROWS`] rows and the bytes of a frame.

use std::collections::BTreeMap;

use brindle_remote_protocol::client::{MAX_USAGE_ROWS, UsageFigures, UsageLimits, UsageMore, UsageRow};
use brindle_remote_protocol::serde_json;

use super::{Day, DayKey, Figures, Ledger};

/// The most bytes the rows of a reply take, encoded; past it, the rest go
/// in `more` as past [`MAX_USAGE_ROWS`].
pub const ROWS_BUDGET: usize = 640 * 1024;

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
    /// The conversations reported in the period; for all time, those the
    /// ledger still follows.
    pub conversations: u32,
    pub more: Option<UsageMore>,
}

/// A totals row's group.
type Group = (Option<String>, String, Option<String>);

impl Ledger {
    /// The totals of the days from `since` to the newest, or of all time
    /// (`Before` rows included) without it, by profile, agent and model,
    /// sorted so; the agents' limits as last reported.
    pub fn query(&self, since: Option<Day>) -> Totals {
        let mut groups: BTreeMap<Group, (Option<(DayKey, String)>, Figures)> = BTreeMap::new();
        for (key, row) in &self.rows {
            let counted = match (since, key.day) {
                (None, DayKey::Before | DayKey::Day(_)) => true,
                (Some(since), DayKey::Day(day)) => day >= since,
                (Some(_), DayKey::Before) => false,
            };
            if !counted {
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
        let mut spent = 0;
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
            let bytes = serde_json::to_vec(&row).map_or(usize::MAX, |encoded| encoded.len() + 1);
            if left == 0 && rows.len() < MAX_USAGE_ROWS && spent + bytes <= ROWS_BUDGET {
                spent += bytes;
                rows.push(row);
            } else {
                left = left.saturating_add(1);
                left_figures.merge(&figures);
            }
        }
        let more = (left > 0).then(|| UsageMore { rows: left, figures: wire_figures(&left_figures) });
        let conversations = self
            .conversations
            .values()
            .filter(|conversation| since.is_none_or(|since| conversation.last_day >= since))
            .count();
        Totals {
            rows,
            limits: self.limits_within_budget(),
            conversations: u32::try_from(conversations).unwrap_or(u32::MAX),
            more,
        }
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
        newest.sort_by_key(|(_, limits)| std::cmp::Reverse(limits.reported_at));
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
            let bytes = serde_json::to_vec(&entry).map_or(usize::MAX, |encoded| encoded.len() + 1);
            if spent + bytes > LIMITS_BUDGET {
                continue;
            }
            spent += bytes;
            kept.push(entry);
        }
        kept.sort_by(|a, b| (&a.profile, &a.agent).cmp(&(&b.profile, &b.agent)));
        kept
    }
}

/// The ledger's figures as the wire carries them: absent fields left out,
/// the cost by currency code.
pub fn wire_figures(figures: &Figures) -> UsageFigures {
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
        cost: figures.cost.iter().map(|(currency, nano)| (currency.as_str().to_string(), nano.get())).collect(),
        ..UsageFigures::default()
    }
}

#[cfg(test)]
mod tests {
    use super::super::fold::tests::{DAY, report, tokens, usd};
    use super::super::{Kind, LimitSource, LimitsReport, RunId, UsageReport};
    use super::*;

    /// Spec "Seven days": the rows of the days since `since`, summed.
    #[test]
    fn the_totals_are_the_rows_since_the_day() {
        let mut ledger = Ledger::default();
        ledger.apply(report("s1", Kind::Turn, Some("m"), tokens(10, 1)), DAY.minus(7));
        ledger.apply(report("s1", Kind::Turn, Some("m"), tokens(20, 2)), DAY.minus(6));
        ledger.apply(report("s1", Kind::Turn, Some("m"), tokens(30, 3)), DAY);
        ledger.apply(report("s2", Kind::RunTotal(RunId(0)), None, usd(5)), DAY);
        let week = ledger.query(Some(DAY.minus(6)));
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
        let all = ledger.query(None);
        assert_eq!(all.rows[1].figures.input, Some(60));
        let today = ledger.query(Some(DAY));
        assert_eq!(today.rows[1].figures.input, Some(30));
        assert_eq!(ledger.query(Some(Day::new(DAY.number() + 1))), Totals::default());
    }

    #[test]
    fn rows_merged_before_count_only_for_all_time() {
        let mut ledger = Ledger::default();
        let key = super::super::RowKey { day: DayKey::Before, profile: None, agent: "a".into(), model: None };
        ledger.rows.insert(key, super::super::fold::Row { title: Some("A".into()), figures: tokens(7, 0) });
        assert_eq!(ledger.query(None).rows[0].figures.input, Some(7));
        assert_eq!(ledger.query(None).rows[0].title.as_deref(), Some("A"));
        assert!(ledger.query(Some(Day::new(0))).rows.is_empty());
    }

    #[test]
    fn past_the_row_bound_more_sums_the_rest() {
        let mut ledger = Ledger::default();
        for model in 0..MAX_USAGE_ROWS + 3 {
            ledger.apply(report("s1", Kind::Turn, Some(&format!("m{model:05}")), tokens(1, 0)), DAY);
        }
        let totals = ledger.query(None);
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
        let totals = ledger.query(None);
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
        let limits = ledger.query(None).limits;
        let bytes = serde_json::to_vec(&limits).unwrap().len();
        assert!(bytes <= LIMITS_BUDGET && limits.len() < 200, "{bytes} {}", limits.len());
        assert_eq!(limits.last().map(|limits| limits.agent.as_str()), Some("agent-199"));
        assert!(limits.iter().all(|limits| limits.source == "codex"));
        assert!(limits.windows(2).all(|pair| pair[0].agent < pair[1].agent));
    }
}
