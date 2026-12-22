//! How full the agent's context window is, and what the session has cost
//! (OpenSpec change `agents-session-info`, decisions 5 and 15), as the
//! Context hover card shows them with the account's limits (OpenSpec
//! change `agents-ui-ai-elements`, decision 9 and G10): its trigger's text,
//! whether it warns, and the card's rows.
//!
//! Pure: numbers in, texts out.

use crate::agent::transcript::{Billing, ContextUsage, Cost, SessionDetails, SpentCost};

use super::ChatModel;
use super::limits::{EpochSeconds, LimitSection, ShownLimit, limit_sections, limits_note};
use super::quota::stale_note;

/// The share of the window from which the note warns: agents compact at
/// about 90–95%, so this leaves a few turns to act.
pub const HIGH_USAGE_PERCENT: u64 = 80;

/// Whether the note warns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageLevel {
    /// Drawn muted, as the options are.
    Normal,
    /// [`HIGH_USAGE_PERCENT`] or more of the window used: drawn in the
    /// warning colour.
    High,
}

impl UsageLevel {
    /// The level's name in the dump.
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::High => "high",
        }
    }
}

/// What the Context card says of the window (OpenSpec change
/// `agents-ui-ai-elements`, decision 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowShown {
    /// `29.8k / 400k`, or `29.8k` with no size.
    pub counts: String,
    /// The share used, rounded down, for the trigger and the bar; `None`
    /// with a size of 0.
    pub percent: Option<u64>,
    pub level: UsageLevel,
}

/// The window's share for `usage`: the share used (rounded down, so a
/// window reads full only when it is), the tokens used and its size.
pub fn window_shown(usage: ContextUsage) -> WindowShown {
    let ContextUsage { used, size } = usage;
    if size == 0 {
        return WindowShown { counts: tokens(used), percent: None, level: UsageLevel::Normal };
    }
    let (used_wide, size_wide) = (u128::from(used), u128::from(size));
    let percent = u64::try_from(used_wide * 100 / size_wide).unwrap_or(u64::MAX);
    let high = used_wide * 100 >= size_wide * u128::from(HIGH_USAGE_PERCENT);
    WindowShown {
        counts: format!("{} / {}", tokens(used), tokens(size)),
        percent: Some(percent),
        level: if high { UsageLevel::High } else { UsageLevel::Normal },
    }
}

/// The Context hover card the prompt input shows (decision 9, G10): its
/// trigger's text and tone, and the card's window, cost and limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextShown {
    /// `7% context`, `9.4k context` with no size; `$0.25` with a cost and
    /// no usage; `Week 50%` with neither.
    pub trigger: String,
    /// High when the window or any limit section warns.
    pub level: UsageLevel,
    pub window: Option<WindowShown>,
    /// The card's `Cost` row (a Brindle addition, G10): the agent's cost,
    /// or Copilot's AI credits (`agents-usage-copilot`).
    pub cost: Option<String>,
    /// The card's limit sections (a Brindle addition, G10).
    pub limits: Vec<LimitSection>,
}

/// What a conversation has spent, as the card's `Cost` row shows it
/// (OpenSpec change `agents-usage-copilot`, decision 8): the agent's own
/// cost, or Copilot's AI credits read beside it.
#[derive(Debug, Clone, PartialEq)]
pub enum Spend {
    Cost(Cost),
    /// The conversation's total as its host's ledger counts it, every
    /// agent process included, by how it was paid for (OpenSpec change
    /// `agents-billing-plan`, decision 6): never empty.
    Total(Vec<SpentCost>),
    /// Billionths of an AI credit, summed from Copilot's usage records.
    Credits { nano: u64 },
}

/// The conversation's spend: its total as the host's ledger counts it when
/// there is one, else the cost the agent sent when it sent one (an older
/// core, or a host with no ledger), else Copilot's credits when the server
/// read at least one usage record (`files.copilot` an object with `records`
/// and `credits_nano` whole numbers, `records` at least 1); none otherwise.
pub fn conversation_spend(details: &SessionDetails) -> Option<Spend> {
    if !details.spent.is_empty() {
        return Some(Spend::Total(details.spent.clone()));
    }
    if let Some(cost) = &details.cost {
        return Some(Spend::Cost(cost.clone()));
    }
    let copilot = details.files.get("copilot")?.as_object()?;
    let records = copilot.get("records")?.as_u64()?;
    let nano = copilot.get("credits_nano")?.as_u64()?;
    (records >= 1).then_some(Spend::Credits { nano })
}

/// The spend, short: a cost as [`cost_label`]; credits as AI credits to
/// two decimals (`1.25 AI credits`), rounded half up in integers, and an
/// amount under half a hundredth but above nothing as `<0.01 AI credits`.
pub fn spend_label(spend: &Spend) -> String {
    match spend {
        Spend::Cost(cost) => cost_label(cost),
        Spend::Total(total) => total_label(total),
        Spend::Credits { nano } => {
            // Hundredths of a credit: 10^7 nano each, half up.
            let hundredths = (u128::from(*nano) + 5_000_000) / 10_000_000;
            if *nano > 0 && hundredths == 0 {
                return "<0.01 AI credits".into();
            }
            format!("{}.{:02} AI credits", hundredths / 100, hundredths % 100)
        }
    }
}

/// The Context a conversation shows for its `usage`, `spend` and the
/// account's `limits` (sections and the nearest one, from
/// [`super::limits`]); none with none of them.
pub fn context_of(
    usage: Option<ContextUsage>,
    spend: Option<&Spend>,
    limits: Vec<LimitSection>,
    nearest: Option<&ShownLimit>,
) -> Option<ContextShown> {
    let window = usage.map(window_shown);
    let cost = spend.map(spend_label);
    let trigger = match (&window, &cost, nearest) {
        (Some(window), _, _) => match window.percent {
            Some(percent) => format!("{percent}% context"),
            None => format!("{} context", window.counts),
        },
        (None, Some(cost), _) => cost.clone(),
        (None, None, Some(nearest)) => nearest.brief.clone(),
        (None, None, None) => return None,
    };
    let warns = window.iter().map(|window| window.level).chain(limits.iter().map(|limit| limit.level));
    let level = if warns.into_iter().any(|level| level == UsageLevel::High) { UsageLevel::High } else { UsageLevel::Normal };
    Some(ContextShown { trigger, level, window, cost, limits })
}

/// A token count, short: under 1,000 as written; then thousands with one
/// decimal (a trailing `.0` dropped) while that reads under `100k`; whole
/// thousands while under `1000k`; then millions, and from there billions,
/// with one decimal. Rounded half up, in integers. A compaction's line
/// reads its counts so too (OpenSpec change `agents-air-extensions`,
/// decision 11), and the settings dialog's Usage tables
/// (`agents-billing-plan`, decision 10).
pub fn tokens(count: u64) -> String {
    let count = u128::from(count);
    if count < 1_000 {
        count.to_string()
    } else if count < 99_950 {
        tenths((count + 50) / 100, "k")
    } else if count < 999_500 {
        format!("{}k", (count + 500) / 1_000)
    } else if count < 999_950_000 {
        tenths((count + 50_000) / 100_000, "M")
    } else {
        tenths((count + 50_000_000) / 100_000_000, "B")
    }
}

/// `tenths` tenths of a unit, with a trailing `.0` dropped.
fn tenths(tenths: u128, unit: &str) -> String {
    match tenths % 10 {
        0 => format!("{}{unit}", tenths / 10),
        rest => format!("{}.{rest}{unit}", tenths / 10),
    }
}

/// What the session has cost, short (`agents-session-info` decision 15):
/// US dollars as `$0.20`, rounded to the cent, and an amount under half a
/// cent but above nothing as `<$0.01`; any other currency as `0.20 EUR`.
/// The amount is the session's to date, as the agent sent it.
pub fn cost_label(cost: &Cost) -> String {
    let Some(amount) = cost.amount.as_f64() else {
        return format!("{} {}", cost.amount, cost.currency);
    };
    let (sign, size) = if amount < 0.0 { ("-", -amount) } else { ("", amount) };
    if cost.currency == "USD" {
        if size > 0.0 && size < 0.005 {
            return format!("{sign}<$0.01");
        }
        return format!("{sign}${size:.2}");
    }
    format!("{sign}{size:.2} {}", cost.currency)
}

/// A whole nano amount in `currency` as [`cost_label`] reads it.
pub fn nano_label(currency: &str, nano: u64) -> String {
    let amount = nano as f64 / 1e9;
    match serde_json::Number::from_f64(amount) {
        Some(amount) => cost_label(&Cost { amount, currency: currency.to_string() }),
        // Unreachable for a finite amount; the nanos as they came.
        None => format!("{nano}e-9 {currency}"),
    }
}

/// A conversation's total as the card's `Cost` row reads it (OpenSpec
/// change `agents-billing-plan`, decision 6): each billed amount, then each
/// subscription amount followed by `list price`, since it is what the use
/// would cost at list prices and not what was billed, then each of unknown
/// payment, the currencies of one kind in the order the host sent them, all
/// joined by commas. The kinds are never added together.
pub fn total_label(total: &[SpentCost]) -> String {
    let mut sorted: Vec<&SpentCost> = total.iter().collect();
    sorted.sort_by_key(|spent| spent.billing);
    sorted
        .iter()
        .map(|spent| {
            let amount = nano_label(&spent.currency, spent.nano.get());
            match spent.billing {
                Billing::Subscription => format!("{amount} list price"),
                Billing::Billed | Billing::Unknown => amount,
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

impl ChatModel {
    /// The Context for the conversation the zone last saw at `now`, so a
    /// reattach, a respawn and a stopped agent follow it; none while the
    /// agent hasn't said.
    pub fn context(&self, now: EpochSeconds) -> Option<ContextShown> {
        let conversation = self.session.conversation()?;
        let zone = self.zone_limits();
        // The windows, then extra usage, each saying when a quota read long
        // ago was read (`agents-quota-status`, decision 9).
        let stale = zone.as_ref().and_then(|zone| stale_note(zone.observed_at, now));
        let mut sections: Vec<LimitSection> = zone
            .as_ref()
            .map(|zone| limit_sections(&zone.limits, now).into_iter().chain(zone.extras.iter().cloned()).collect())
            .unwrap_or_default();
        if let Some(note) = &stale {
            for section in &mut sections {
                section.label.push_str(note);
            }
        }
        let nearest = zone.as_ref().and_then(|zone| limits_note(&zone.limits, now).shown);
        let spend = conversation_spend(&conversation.details);
        context_of(conversation.usage, spend.as_ref(), sections, nearest.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(used: u64, size: u64) -> WindowShown {
        window_shown(ContextUsage { used, size })
    }

    fn trigger(used: u64, size: u64) -> String {
        context_of(Some(ContextUsage { used, size }), None, Vec::new(), None).unwrap().trigger
    }

    #[test]
    fn token_counts_read_short() {
        for (count, text) in [
            (0, "0"),
            (1, "1"),
            (950, "950"),
            (999, "999"),
            (1_000, "1k"),
            (9_449, "9.4k"),
            (9_949, "9.9k"),
            (9_950, "10k"),
            (14_000, "14k"),
            (29_754, "29.8k"),
            (99_949, "99.9k"),
            (99_950, "100k"),
            (258_400, "258k"),
            (922_000, "922k"),
            (999_499, "999k"),
            (999_500, "1M"),
            (999_950, "1M"),
            (1_000_000, "1M"),
            (1_048_576, "1M"),
            (1_500_000, "1.5M"),
            (12_345_678, "12.3M"),
            (999_949_999, "999.9M"),
            (999_950_000, "1B"),
            (1_250_000_000, "1.3B"),
            (u64::MAX, "18446744073.7B"),
        ] {
            assert_eq!(tokens(count), text, "{count}");
        }
    }

    #[test]
    fn the_trigger_reads_the_share_and_the_card_the_counts() {
        assert_eq!(note(29_754, 400_000), WindowShown { counts: "29.8k / 400k".into(), percent: Some(7), level: UsageLevel::Normal });
        assert_eq!(trigger(29_754, 400_000), "7% context");
        assert_eq!(note(14_201, 258_400).counts, "14.2k / 258k");
        assert_eq!(trigger(14_201, 258_400), "5% context");
        assert_eq!(note(0, 1_048_576).counts, "0 / 1M");
        assert_eq!(note(1, 1_048_576).percent, Some(0));
        assert_eq!(trigger(398_400, 400_000), "99% context", "rounded down, never a full window");
        assert_eq!(trigger(412_000, 400_000), "103% context", "over the size, as said");
        assert_eq!(note(u64::MAX, u64::MAX).percent, Some(100));
        assert_eq!(note(u64::MAX, 1).percent, Some(u64::MAX), "a share past u64 saturates");
    }

    #[test]
    fn the_note_warns_from_eighty_percent() {
        assert_eq!(note(320_000, 400_000).level, UsageLevel::High, "exactly 80%");
        assert_eq!(note(319_999, 400_000).level, UsageLevel::Normal, "just under");
        assert_eq!(note(340_000, 400_000).level, UsageLevel::High);
        assert_eq!(note(412_000, 400_000).level, UsageLevel::High);
        assert_eq!(note(u64::MAX, u64::MAX).level, UsageLevel::High);
        assert_eq!(UsageLevel::High.name(), "high");
        assert_eq!(UsageLevel::Normal.name(), "normal");
    }

    #[test]
    fn a_window_of_no_size_shows_the_count_alone() {
        assert_eq!(note(29_754, 0), WindowShown { counts: "29.8k".into(), percent: None, level: UsageLevel::Normal });
        assert_eq!(trigger(9_449, 0), "9.4k context");
        assert_eq!(note(u64::MAX, 0).level, UsageLevel::Normal);
    }

    fn cost(amount: f64, currency: &str) -> Cost {
        Cost { amount: serde_json::Number::from_f64(amount).unwrap(), currency: currency.into() }
    }

    /// Decision 15: the captures' cumulative costs, to the cent.
    #[test]
    fn a_cost_reads_in_dollars_to_the_cent_or_with_its_currency() {
        for (amount, currency, text) in [
            (0.1044066, "USD", "$0.10"),
            (0.2040919, "USD", "$0.20"),
            (0.258066, "USD", "$0.26"),
            (0.0052, "USD", "$0.01"),
            (0.004, "USD", "<$0.01"),
            (0.0, "USD", "$0.00"),
            (1234.5, "USD", "$1234.50"),
            (-0.5, "USD", "-$0.50"),
            (0.2, "EUR", "0.20 EUR"),
            (-0.001, "USD", "-<$0.01"),
        ] {
            assert_eq!(cost_label(&cost(amount, currency)), text, "{amount} {currency}");
        }
        let whole = Cost { amount: 3.into(), currency: "USD".into() };
        assert_eq!(cost_label(&whole), "$3.00");
    }

    #[test]
    fn the_cost_is_a_row_of_the_card_or_the_trigger_alone_and_never_warns() {
        let used = ContextUsage { used: 340_000, size: 400_000 };
        let usage = Some(used);
        let usd = Spend::Cost(cost(0.2040919, "USD"));
        assert_eq!(context_of(None, None, Vec::new(), None), None);
        assert_eq!(
            context_of(usage, Some(&usd), Vec::new(), None),
            Some(ContextShown {
                trigger: "85% context".into(),
                level: UsageLevel::High,
                window: Some(window_shown(used)),
                cost: Some("$0.20".into()),
                limits: Vec::new(),
            })
        );
        let alone = context_of(None, Some(&Spend::Cost(cost(0.25, "USD"))), Vec::new(), None).unwrap();
        assert_eq!((alone.trigger.as_str(), alone.level, alone.window), ("$0.25", UsageLevel::Normal, None));
        assert_eq!(context_of(None, Some(&Spend::Cost(cost(0.2, "EUR"))), Vec::new(), None).unwrap().trigger, "0.20 EUR");
    }

    fn spent(billing: Billing, currency: &str, nano: u64) -> SpentCost {
        SpentCost { billing, currency: currency.into(), nano: crate::agent::transcript::Nano::new(nano) }
    }

    fn shown_total(total: Vec<SpentCost>, usage: Option<ContextUsage>) -> ContextShown {
        let details = SessionDetails { spent: total, ..SessionDetails::default() };
        context_of(usage, conversation_spend(&details).as_ref(), Vec::new(), None).unwrap()
    }

    /// `agents-billing-plan` 4.3, the agent-zones delta: a continued
    /// conversation's total as the ledger counts it, a subscription's
    /// amount as list price, both with the billed first, several
    /// currencies joined, a sliver; and the agent's own figure only when
    /// the host sent no total.
    #[test]
    fn the_total_reads_billed_then_list_price_then_unknown() {
        let usage = Some(ContextUsage { used: 43_983, size: 1_000_000 });
        let billed = shown_total(vec![spent(Billing::Billed, "USD", 420_000_000)], usage);
        assert_eq!((billed.trigger.as_str(), billed.cost.as_deref()), ("4% context", Some("$0.42")), "a continued conversation");
        let list = shown_total(vec![spent(Billing::Subscription, "USD", 420_000_000)], None);
        assert_eq!((list.trigger.as_str(), list.cost.as_deref()), ("$0.42 list price", Some("$0.42 list price")));
        let both = shown_total(
            vec![
                spent(Billing::Unknown, "USD", 30_000_000),
                spent(Billing::Subscription, "USD", 100_000_000),
                spent(Billing::Billed, "USD", 150_000_000),
            ],
            None,
        );
        assert_eq!(both.cost.as_deref(), Some("$0.15, $0.10 list price, $0.03"), "the ledger's kinds in order, unknown as the amount alone");
        let two = shown_total(vec![spent(Billing::Billed, "USD", 420_000_000), spent(Billing::Billed, "EUR", 200_000_000)], None);
        assert_eq!(two.cost.as_deref(), Some("$0.42, 0.20 EUR"), "currencies joined by commas");
        let sliver = shown_total(vec![spent(Billing::Billed, "USD", 4_000_000)], None);
        assert_eq!(sliver.trigger, "<$0.01");
        assert_eq!(total_label(&[]), "");
        // The agent's own figure when the host sent no total, and the total
        // over it when it did.
        let process = Some(cost(0.12, "USD"));
        let without = SessionDetails { cost: process.clone(), ..SessionDetails::default() };
        assert_eq!(conversation_spend(&without), Some(Spend::Cost(cost(0.12, "USD"))), "no ledger");
        let with = SessionDetails { cost: process, spent: vec![spent(Billing::Billed, "USD", 420_000_000)], ..SessionDetails::default() };
        assert_eq!(spend_label(&conversation_spend(&with).unwrap()), "$0.42");
        let nothing = shown_total(vec![spent(Billing::Billed, "USD", 100_000_000)], usage);
        assert_eq!(nothing.level, UsageLevel::Normal, "the cost never changes the level");
    }

    fn details(cost: Option<Cost>, files: serde_json::Value) -> SessionDetails {
        let serde_json::Value::Object(files) = files else {
            panic!("an object");
        };
        SessionDetails { cost, files, ..SessionDetails::default() }
    }

    fn credits(nano: u64) -> Spend {
        Spend::Credits { nano }
    }

    /// `agents-usage-copilot`, decision 8: Copilot's credits when the
    /// agent sent no cost and the server read a usage record.
    #[test]
    fn the_spend_is_the_agents_cost_else_copilots_credits() {
        let copilot = |entry: serde_json::Value| details(None, serde_json::json!({"copilot": entry}));
        let read = copilot(serde_json::json!({"credits_nano": 1_250_000_000_u64, "cost": 1.33, "records": 2, "status": "complete"}));
        assert_eq!(conversation_spend(&read), Some(credits(1_250_000_000)));
        // The agent's own cost first.
        let both = SessionDetails { cost: Some(cost(0.25, "USD")), ..read.clone() };
        assert_eq!(conversation_spend(&both), Some(Spend::Cost(cost(0.25, "USD"))));
        // Credits of 0 from records read as such.
        assert_eq!(conversation_spend(&copilot(serde_json::json!({"credits_nano": 0, "records": 1}))), Some(credits(0)));
        // No record read, or an entry of another shape: nothing.
        for entry in [
            serde_json::json!({"credits_nano": 0, "cost": 0.0, "records": 0}),
            serde_json::json!({"credits_nano": "1250000000", "records": 2}),
            serde_json::json!({"credits_nano": 1.5, "records": 2}),
            serde_json::json!({"credits_nano": 5, "records": "2"}),
            serde_json::json!({"credits_nano": 5}),
            serde_json::json!([1, 2]),
            serde_json::json!(7),
        ] {
            assert_eq!(conversation_spend(&copilot(entry.clone())), None, "{entry}");
        }
        assert_eq!(conversation_spend(&details(None, serde_json::json!({}))), None);
        // Codex's entry is no spend.
        let codex = details(None, serde_json::json!({"codex": {"rate_limits": {}}}));
        assert_eq!(conversation_spend(&codex), None);
    }

    #[test]
    fn credits_read_to_the_hundredth_rounded_half_up() {
        for (nano, text) in [
            (1_250_000_000, "1.25 AI credits"),
            (3_000_000_000, "3.00 AI credits"),
            (1_000_000, "<0.01 AI credits"),
            (4_999_999, "<0.01 AI credits"),
            (5_000_000, "0.01 AI credits"),
            (0, "0.00 AI credits"),
            (208_996_000, "0.21 AI credits"),
            (230_286_000, "0.23 AI credits"),
            (14_994_999_999, "14.99 AI credits"),
            (14_995_000_000, "15.00 AI credits"),
            (u64::MAX, "18446744073.71 AI credits"),
        ] {
            assert_eq!(spend_label(&credits(nano)), text, "{nano}");
        }
        assert_eq!(spend_label(&Spend::Cost(cost(0.25, "USD"))), "$0.25", "Claude's cost unchanged");
    }

    /// Every scenario of "Copilot's AI credits under the prompt input".
    #[test]
    fn copilots_credits_are_the_cost_row_and_never_warn() {
        let usage = Some(ContextUsage { used: 29_754, size: 400_000 });
        let with = context_of(usage, Some(&credits(1_250_000_000)), Vec::new(), None).unwrap();
        assert_eq!((with.trigger.as_str(), with.cost.as_deref(), with.level), ("7% context", Some("1.25 AI credits"), UsageLevel::Normal));
        let alone = context_of(None, Some(&credits(3_000_000_000)), Vec::new(), None).unwrap();
        assert_eq!((alone.trigger.as_str(), alone.level), ("3.00 AI credits", UsageLevel::Normal));
        let sliver = context_of(None, Some(&credits(1_000_000)), Vec::new(), None).unwrap();
        assert_eq!(sliver.trigger, "<0.01 AI credits");
        // The agent's own cost first.
        let both = details(Some(cost(0.25, "USD")), serde_json::json!({"copilot": {"credits_nano": 1_250_000_000_u64, "records": 2}}));
        let first = context_of(usage, conversation_spend(&both).as_ref(), Vec::new(), None).unwrap();
        assert_eq!(first.cost.as_deref(), Some("$0.25"));
        // 0 records: no `Cost` row.
        let none = details(None, serde_json::json!({"copilot": {"credits_nano": 0, "cost": 0.0, "records": 0, "status": "complete"}}));
        let shown = context_of(usage, conversation_spend(&none).as_ref(), Vec::new(), None).unwrap();
        assert_eq!(shown.cost, None);
    }

    /// G10: the limit sections are the card's, a warning one warns the
    /// trigger, and with neither usage nor cost the trigger reads the
    /// nearest limit.
    #[test]
    fn the_limits_are_sections_and_the_nearest_reads_alone() {
        let section = |percent: u64, level: UsageLevel| LimitSection {
            name: "Week".into(),
            percent,
            label: format!("{percent}% · resets 2d"),
            level,
        };
        let nearest = ShownLimit { index: 0, label: "Week 50% · resets 2d".into(), brief: "Week 50%".into(), level: UsageLevel::Normal };
        let usage = Some(ContextUsage { used: 29_754, size: 400_000 });
        let calm = context_of(usage, None, vec![section(50, UsageLevel::Normal)], Some(&nearest)).unwrap();
        assert_eq!((calm.trigger.as_str(), calm.level), ("7% context", UsageLevel::Normal));
        assert_eq!(calm.limits, vec![section(50, UsageLevel::Normal)]);
        let warned = context_of(usage, None, vec![section(81, UsageLevel::High)], Some(&nearest)).unwrap();
        assert_eq!((warned.trigger.as_str(), warned.level), ("7% context", UsageLevel::High), "a window warns the trigger");
        let alone = context_of(None, None, vec![section(50, UsageLevel::Normal)], Some(&nearest)).unwrap();
        assert_eq!((alone.trigger.as_str(), alone.window, alone.cost), ("Week 50%", None, None));
    }
}
