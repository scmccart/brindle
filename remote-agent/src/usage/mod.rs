//! The usage ledger (OpenSpec change `agents-usage-ledger`): the figures
//! the agents of the conversations Brindle started on this host reported,
//! totalled by UTC day, profile, agent and model. Pure: the core's shell
//! (`server/core/usage.rs`) reads the clock and the file, folds each report
//! the reducer makes ([`UsageReport`]) into the [`Ledger`] with the day it
//! read, saves it, and answers `USAGE` from [`Ledger::query`].
//!
//! - `fold`: the ledger and how a report joins it, by the owner rules of
//!   design decision 5 (the agent's own figures are authoritative: a total
//!   replaces, a turn adds, records fill only what nothing else reports),
//!   the limits kept as reported (decision 8), and the bounds (decision 9);
//!   each cost kept by how it was paid for ([`billing_of`]), old rows
//!   merged per month, and each profile's plan (OpenSpec change
//!   `agents-billing-plan`, decisions 2 to 4 and 7);
//! - `query`: the totals of a span of days, by profile, agent and model
//!   (decision 11), its conversations, and a conversation's total cost
//!   (`agents-billing-plan`, decisions 4 to 6);
//! - `file`: the ledger file's encoding and decoding (format 1) and where
//!   it goes (decision 2);
//! - `agy`: Antigravity's limits as `agy usage` prints them (OpenSpec
//!   change `agents-usage-antigravity`, decisions 1 and 3): which program
//!   is Antigravity's, the command, the JSON and text parsers, and the
//!   outcome of a read (`program::RunOutcome` in, its closed outcome out);
//! - `readers`: when a profile's limits may be read again, what a request
//!   joins, what a `QUOTA_READ` reads and where a read goes (decisions 4
//!   and 5).
//!
//! A Band 2 helper module beside `acp` and `agent_files` (`ports R15`):
//! `acp` and `server` name it, and it names neither, taking the agent's
//! name, the profile and the conversation as plain values. It names
//! `agent_files`, beside it, for whose files a figure's agent is read as
//! ([`kind_of`]), and `program`, beside it, for what a bounded run of `agy`
//! came to.

pub mod agy;
pub mod file;
pub mod fold;
pub mod query;
pub mod readers;

use std::collections::BTreeMap;

use brindle_remote_protocol::client::BillingSetting;
use brindle_remote_protocol::serde_json;
use brindle_transcript::{AccountKind, Billing, Login};

use crate::agent_files::Source;
use fold::Ledger;

/// Seconds in a day.
const DAY_SECONDS: u64 = 86_400;

/// The longest text the ledger keeps (a profile, an agent's name or title,
/// a model, a session id), in bytes, cut at a character: bounded, so a
/// reply's rows stay within a frame.
pub const MAX_TEXT: usize = 256;

/// The most costs a conversation's total is sent as (OpenSpec change
/// `agents-billing-plan`, decision 6), each paid for one way in one
/// currency: an agent that named more would only have made up codes.
pub const MAX_SPENT: usize = 32;

/// A UTC day: days since 1970-01-01.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day(u32);

impl Day {
    pub const fn new(days: u32) -> Day {
        Day(days)
    }

    /// The UTC day of a wall clock reading, in seconds since the epoch.
    pub fn of(epoch_seconds: u64) -> Day {
        Day(u32::try_from(epoch_seconds / DAY_SECONDS).unwrap_or(u32::MAX))
    }

    /// Days since 1970-01-01.
    pub fn number(self) -> u32 {
        self.0
    }

    /// The day `days` before this one, or the first day.
    pub fn minus(self, days: u32) -> Day {
        Day(self.0.saturating_sub(days))
    }
}

/// A UTC calendar month (OpenSpec change `agents-billing-plan`, decision
/// 4): a year and a month from 1 to 12.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct YearMonth {
    year: u32,
    month: u32,
}

impl YearMonth {
    /// `None` for a month that isn't one, or a year no [`Day`] is in.
    pub fn new(year: u32, month: u32) -> Option<YearMonth> {
        ((1970..=LAST_YEAR).contains(&year) && (1..=12).contains(&month)).then_some(YearMonth { year, month })
    }

    /// The month of `day` (Howard Hinnant's `civil_from_days`).
    pub fn of(day: Day) -> YearMonth {
        let z = u64::from(day.0) + 719_468;
        let era = z / 146_097;
        let doe = z % 146_097;
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + u64::from(month <= 2);
        YearMonth {
            year: u32::try_from(year).unwrap_or(u32::MAX),
            month: u32::try_from(month).unwrap_or(12),
        }
    }

    pub fn first_day(self) -> Day {
        days_from_civil(self.year, self.month)
    }

    pub fn last_day(self) -> Day {
        let next = match self.month {
            12 => days_from_civil(self.year.saturating_add(1), 1),
            month => days_from_civil(self.year, month + 1),
        };
        next.minus(1)
    }

    /// The month as the ledger file names it, `2026-07`.
    pub fn key(self) -> String {
        format!("{:04}-{:02}", self.year, self.month)
    }

    /// The month [`YearMonth::key`] names.
    pub fn from_key(key: &str) -> Option<YearMonth> {
        let (year, month) = key.split_once('-')?;
        let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        if month.len() != 2 || !digits(year) || !digits(month) {
            return None;
        }
        YearMonth::new(year.parse().ok()?, month.parse().ok()?)
    }
}

/// The year of the last [`Day`], so every day's month is one
/// [`YearMonth::new`] takes.
const LAST_YEAR: u32 = 11_761_191;

/// The first day of a month (Howard Hinnant's `days_from_civil`), from
/// 1970 on.
fn days_from_civil(year: u32, month: u32) -> Day {
    let year = u64::from(year) - u64::from(month <= 2);
    let era = year / 400;
    let yoe = year % 400;
    let mp = u64::from((month + 9) % 12);
    let doy = (153 * mp + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Day(u32::try_from((era * 146_097 + doe).saturating_sub(719_468)).unwrap_or(u32::MAX))
}

/// A row's day: a UTC day; a month, where the rows past the bound are
/// merged (`agents-billing-plan`, decision 4); or before every day kept
/// apart, where a build before months merged them (design decision 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DayKey {
    Before,
    Month(YearMonth),
    Day(Day),
}

/// The days a query counts, both ends included, each open when `None`:
/// neither is all time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Span {
    pub since: Option<Day>,
    pub until: Option<Day>,
}

impl Span {
    fn holds(self, first: Day, last: Day) -> bool {
        self.since.is_none_or(|since| since <= first) && self.until.is_none_or(|until| last <= until)
    }

    /// Whether a row of `day` counts: a day in the span, a month the span
    /// holds whole, and a row from before the months only for all time.
    pub fn counts(self, day: DayKey) -> bool {
        match day {
            DayKey::Before => self == Span::default(),
            DayKey::Month(month) => self.holds(month.first_day(), month.last_day()),
            DayKey::Day(day) => self.holds(day, day),
        }
    }
}

/// What a ledger row totals: one day, profile, agent and model. `profile`
/// is the name the client gave when the conversation started, `agent` the
/// agent's `initialize` name (empty when it sent none), and `model` what
/// the figures name, or none.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RowKey {
    pub day: DayKey,
    pub profile: Option<String>,
    pub agent: String,
    pub model: Option<String>,
}

/// An amount of money in whole billionths of its currency's unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Nano(u64);

impl Nano {
    #[cfg(test)]
    pub const fn new(nano: u64) -> Nano {
        Nano(nano)
    }

    pub fn get(self) -> u64 {
        self.0
    }

    /// The amount a reported decimal (`0.00903`, `12`, `1.5e-3`) names,
    /// rounded half up to a whole nano; `None` for a negative amount, one
    /// that isn't a decimal number, or one past `u64` nanos. The one
    /// crossing from an agent's cost to the ledger's (`types R5`).
    pub fn from_decimal(text: &str) -> Option<Nano> {
        let (mantissa, exponent) = match text.find(['e', 'E']) {
            Some(at) => (&text[..at], text[at + 1..].parse::<i32>().ok()?),
            None => (text, 0),
        };
        let mantissa = mantissa.strip_prefix('+').unwrap_or(mantissa);
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let all_digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        if whole.is_empty() && fraction.is_empty() || !all_digits(whole) || !all_digits(fraction) {
            return None;
        }
        // The digits, and where the unit's point falls among them once
        // scaled to nanos.
        let digits: Vec<u8> = whole.bytes().chain(fraction.bytes()).map(|byte| byte - b'0').collect();
        let point = i64::try_from(whole.len()).ok()? + i64::from(exponent) + 9;
        let mut nano: u64 = 0;
        for (index, digit) in digits.iter().enumerate() {
            let index = i64::try_from(index).ok()?;
            if index < point {
                nano = nano.checked_mul(10)?.checked_add(u64::from(*digit))?;
            } else {
                if index == point && *digit >= 5 {
                    nano = nano.checked_add(1)?;
                }
                break;
            }
        }
        let short = point - i64::try_from(digits.len()).ok()?;
        for _ in 0..short.max(0) {
            if nano == 0 {
                break;
            }
            nano = nano.checked_mul(10)?;
        }
        Some(Nano(nano))
    }
}

/// A currency's code as the agent sent it (`USD`): never empty, at most 16
/// bytes, no control characters. Amounts of two currencies are never
/// summed.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Currency(String);

impl Currency {
    pub fn new(code: &str) -> Option<Currency> {
        let fits = !code.is_empty() && code.len() <= 16 && !code.chars().any(char::is_control);
        fits.then(|| Currency(code.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One figure the ledger counts: closed, so every figure is handled at each
/// `match` (`types R1`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Figure {
    Input,
    Output,
    CacheRead,
    CacheWrite,
    Thinking,
    Requests,
    Turns,
    /// Copilot's AI credits, in its own nano-AIU.
    Credits,
    /// Copilot's premium requests, in thousandths.
    Premium,
    /// A cost in one currency, in nanos.
    Cost(Currency),
}

impl Figure {
    /// The figure's name in the ledger file.
    pub fn key(&self) -> String {
        match self {
            Figure::Input => "input".into(),
            Figure::Output => "output".into(),
            Figure::CacheRead => "cache_read".into(),
            Figure::CacheWrite => "cache_write".into(),
            Figure::Thinking => "thinking".into(),
            Figure::Requests => "requests".into(),
            Figure::Turns => "turns".into(),
            Figure::Credits => "credits_nano".into(),
            Figure::Premium => "premium_milli".into(),
            Figure::Cost(currency) => format!("cost:{}", currency.as_str()),
        }
    }

    /// The figure named `key`, or `None` for one this build doesn't know
    /// (a newer build's).
    pub fn from_key(key: &str) -> Option<Figure> {
        Some(match key {
            "input" => Figure::Input,
            "output" => Figure::Output,
            "cache_read" => Figure::CacheRead,
            "cache_write" => Figure::CacheWrite,
            "thinking" => Figure::Thinking,
            "requests" => Figure::Requests,
            "turns" => Figure::Turns,
            "credits_nano" => Figure::Credits,
            "premium_milli" => Figure::Premium,
            other => Figure::Cost(Currency::new(other.strip_prefix("cost:")?)?),
        })
    }
}

/// Costs by how they were paid for and by currency (OpenSpec change
/// `agents-billing-plan`, decision 3): no amount without both, and no sum
/// across either.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Costs {
    billed: BTreeMap<Currency, Nano>,
    subscription: BTreeMap<Currency, Nano>,
    unknown: BTreeMap<Currency, Nano>,
}

impl Costs {
    /// The costs paid for as `billing` says, by currency.
    pub fn of(&self, billing: Billing) -> &BTreeMap<Currency, Nano> {
        match billing {
            Billing::Billed => &self.billed,
            Billing::Subscription => &self.subscription,
            Billing::Unknown => &self.unknown,
        }
    }

    fn set(&mut self, billing: Billing, currency: Currency, nano: Nano) {
        let costs = match billing {
            Billing::Billed => &mut self.billed,
            Billing::Subscription => &mut self.subscription,
            Billing::Unknown => &mut self.unknown,
        };
        costs.insert(currency, nano);
    }

    /// Every cost: the billed ones, a subscription's, then those not
    /// known, each by currency.
    pub fn iter(&self) -> impl Iterator<Item = (Billing, &Currency, Nano)> {
        BILLINGS.into_iter().flat_map(|billing| self.of(billing).iter().map(move |(currency, nano)| (billing, currency, *nano)))
    }

    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }

    #[cfg(test)]
    pub fn one(billing: Billing, code: &str, nano: u64) -> Costs {
        let mut costs = Costs::default();
        costs.set(billing, Currency::new(code).expect("a currency"), Nano(nano));
        costs
    }
}

/// Every way a cost is paid for, in the order they are shown.
pub const BILLINGS: [Billing; 3] = [Billing::Billed, Billing::Subscription, Billing::Unknown];

/// How a cost reported now is paid for (`agents-billing-plan`, decision 2):
/// what the profile says when it says, else what the agent's login is. A
/// subscription's cost is what the use would cost at list prices; an API
/// key, another cloud and a gateway are each charged per use; anything
/// else isn't known, and Brindle never guesses from an environment or a
/// file.
pub fn billing_of(setting: BillingSetting, login: Option<&Login>) -> Billing {
    match setting {
        BillingSetting::Api => Billing::Billed,
        BillingSetting::Subscription => Billing::Subscription,
        BillingSetting::Auto => match login.map(|login| &login.kind) {
            Some(AccountKind::Subscription) => Billing::Subscription,
            Some(AccountKind::ApiKey | AccountKind::External | AccountKind::Gateway) => Billing::Billed,
            Some(AccountKind::None | AccountKind::Unstated | AccountKind::Other(_)) | None => Billing::Unknown,
        },
    }
}

/// A set of figures, each absent when nothing reported it: absent is not
/// zero (`types R7`). Costs are kept by how they were paid for and per
/// currency.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Figures {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cache_read: Option<u64>,
    pub cache_write: Option<u64>,
    pub thinking: Option<u64>,
    pub requests: Option<u64>,
    pub turns: Option<u64>,
    pub credits_nano: Option<u64>,
    pub premium_milli: Option<u64>,
    pub cost: Costs,
}

impl Figures {
    /// The value of `figure`, if reported; a cost's is the one paid for as
    /// `billing` says, which no other figure is split by.
    pub fn get(&self, figure: &Figure, billing: Billing) -> Option<u64> {
        match figure {
            Figure::Cost(currency) => self.cost.of(billing).get(currency).map(|nano| nano.get()),
            Figure::Input => self.input,
            Figure::Output => self.output,
            Figure::CacheRead => self.cache_read,
            Figure::CacheWrite => self.cache_write,
            Figure::Thinking => self.thinking,
            Figure::Requests => self.requests,
            Figure::Turns => self.turns,
            Figure::Credits => self.credits_nano,
            Figure::Premium => self.premium_milli,
        }
    }

    /// Adds `amount` to `figure`, a cost's paid for as `billing` says,
    /// which is then reported even when `amount` is 0.
    pub fn add(&mut self, figure: &Figure, billing: Billing, amount: u64) {
        let value = self.get(figure, billing).unwrap_or(0).saturating_add(amount);
        self.set(figure, billing, value);
    }

    /// Takes `amount` from `figure`, not below 0; a figure taken to 0
    /// stays reported, and an absent one stays absent.
    pub fn take(&mut self, figure: &Figure, billing: Billing, amount: u64) {
        if let Some(value) = self.get(figure, billing) {
            self.set(figure, billing, value.saturating_sub(amount));
        }
    }

    fn set(&mut self, figure: &Figure, billing: Billing, value: u64) {
        let slot = match figure {
            Figure::Cost(currency) => {
                self.cost.set(billing, currency.clone(), Nano(value));
                return;
            }
            Figure::Input => &mut self.input,
            Figure::Output => &mut self.output,
            Figure::CacheRead => &mut self.cache_read,
            Figure::CacheWrite => &mut self.cache_write,
            Figure::Thinking => &mut self.thinking,
            Figure::Requests => &mut self.requests,
            Figure::Turns => &mut self.turns,
            Figure::Credits => &mut self.credits_nano,
            Figure::Premium => &mut self.premium_milli,
        };
        *slot = Some(value);
    }

    /// Every reported figure but the costs with its value, in [`Figure`]'s
    /// order.
    pub fn counts(&self) -> Vec<(Figure, u64)> {
        let counted = [
            Figure::Input,
            Figure::Output,
            Figure::CacheRead,
            Figure::CacheWrite,
            Figure::Thinking,
            Figure::Requests,
            Figure::Turns,
            Figure::Credits,
            Figure::Premium,
        ];
        counted
            .into_iter()
            .filter_map(|figure| self.get(&figure, Billing::Unknown).map(|value| (figure, value)))
            .collect()
    }

    /// Adds every figure `other` reports, each cost to those paid for the
    /// same way.
    pub fn merge(&mut self, other: &Figures) {
        for (figure, value) in other.counts() {
            self.add(&figure, Billing::Unknown, value);
        }
        for (billing, currency, nano) in other.cost.iter() {
            self.add(&Figure::Cost(currency.clone()), billing, nano.get());
        }
    }

    /// Whether no figure is reported.
    pub fn is_empty(&self) -> bool {
        self.counts().is_empty() && self.cost.is_empty()
    }
}

/// One agent process that ran a conversation, numbered from the ledger's
/// own counter ([`Ledger::new_run`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RunId(pub u64);

/// What a reported figure is (design decision 4), which says how it joins
/// the count (decision 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A running total for this agent process.
    RunTotal(RunId),
    /// A running total for the whole conversation.
    ConversationTotal,
    /// This turn's own figure.
    Turn,
    /// The sum of the agent's own per-response records, whole file.
    Records,
}

impl Kind {
    /// The agent process a running total is of; none for every other kind.
    pub fn run(self) -> Option<RunId> {
        match self {
            Kind::RunTotal(run) => Some(run),
            Kind::ConversationTotal | Kind::Turn | Kind::Records => None,
        }
    }
}

/// Where a figure the reducer reports comes from: the rows of design
/// decision 4's table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reported {
    /// `usage_update`'s typed `cost`.
    Cost,
    /// A prompt answer's `usage`, and its `_meta.quota.model_usage`.
    PromptUsage,
    /// Codex's rollout `token_count.info.total_token_usage`.
    RolloutTotal,
    /// The sums of the agent's own per-response records, read beside it
    /// (Copilot's `events.jsonl`, Claude's transcript).
    Records,
    /// Brindle's count of prompt answers.
    Turns,
}

/// What a figure is, before the run a running total belongs to is known
/// ([`Kind`] without its [`RunId`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Meaning {
    RunTotal,
    ConversationTotal,
    Turn,
    Records,
}

impl Meaning {
    /// The kind of a figure of this meaning reported by the agent process
    /// `run`: `None` for a running total with no run known (a session
    /// adopted from a state written before the ledger), which can't be
    /// told from another process's and isn't counted.
    pub fn kind(self, run: Option<RunId>) -> Option<Kind> {
        match self {
            Meaning::RunTotal => run.map(Kind::RunTotal),
            Meaning::ConversationTotal => Some(Kind::ConversationTotal),
            Meaning::Turn => Some(Kind::Turn),
            Meaning::Records => Some(Kind::Records),
        }
    }
}

/// What a figure from `reported` is for the agent whose files are read as
/// `source` (none for any other agent): design decision 4's table, with
/// ACP's meaning for every agent not named, so a new agent counts
/// correctly if it follows ACP and one that doesn't is named here with the
/// capture that pins it.
pub fn kind_of(source: Option<Source>, reported: Reported) -> Meaning {
    match reported {
        // ACP calls it the session's cumulative cost; Claude's starts
        // again in a new process (capture U3).
        Reported::Cost => Meaning::RunTotal,
        Reported::PromptUsage => match source {
            // Copilot's only grows within a process and starts again in a
            // new one, after a `session/load` too (capture U2).
            Some(Source::Copilot) => Meaning::RunTotal,
            Some(Source::Codex | Source::Claude) | None => Meaning::Turn,
        },
        // Goes on across a resume in a new process (capture C1).
        Reported::RolloutTotal => Meaning::ConversationTotal,
        Reported::Records => Meaning::Records,
        Reported::Turns => Meaning::Turn,
    }
}

/// Whether the input tokens of a figure from `reported`, for the agent
/// read as `source`, hold its cached input, which the ledger keeps apart
/// (`input` is the input not read from the cache, as ACP's `inputTokens`
/// is for Claude, Codex and Antigravity). Codex's rollout counts
/// `input_tokens` with `cached_input_tokens` inside it (14269 of which
/// 11008, decision 5), and Copilot's answers and records count
/// `inputTokens` with the cache read inside it (their `totalTokens` is
/// input and output alone: `copilot-1.0.125-usage-continue.log` 18119 +
/// 20 = 18139 with 1536 read from the cache).
pub fn input_holds_cache(source: Option<Source>, reported: Reported) -> bool {
    match (reported, source) {
        (Reported::RolloutTotal, _) => true,
        (Reported::PromptUsage | Reported::Records, Some(Source::Copilot)) => true,
        // Claude's transcript counts `input_tokens` apart from the cache,
        // as Anthropic's API does (capture U1: 2 input beside 23078 read).
        (Reported::PromptUsage | Reported::Records, Some(Source::Codex | Source::Claude) | None) => false,
        (Reported::Cost | Reported::Turns, _) => false,
    }
}

/// Reported token counts as the ledger's figures, each absent when not
/// reported: `input` less `cache_read` (saturating) when the agent's input
/// holds its cached input ([`input_holds_cache`]), so the ledger's `input`
/// and `cache_read` never overlap. The one crossing from an agent's token
/// counts to the ledger's (`types R5`); thinking is kept as reported and
/// never added to output.
pub fn token_figures(
    input: Option<u64>,
    output: Option<u64>,
    cache_read: Option<u64>,
    cache_write: Option<u64>,
    thinking: Option<u64>,
    holds_cache: bool,
) -> Figures {
    let input = match (input, cache_read) {
        (Some(input), Some(cached)) if holds_cache => Some(input.saturating_sub(cached)),
        (input, _) => input,
    };
    Figures {
        input,
        output,
        cache_read,
        cache_write,
        thinking,
        ..Figures::default()
    }
}

/// Copilot's premium requests (its records' summed `cost`, the request
/// multiplier) in whole thousandths, rounded half up; `None` for a
/// negative, non-finite or too large sum.
pub fn premium_milli(cost: f64) -> Option<u64> {
    let milli = (cost * 1000.0).round();
    (milli.is_finite() && milli >= 0.0 && milli < u64::MAX as f64).then_some(milli as u64)
}

/// What a report's figures cover (`agents-usage-ledger` task 2.1, beside
/// decision 5): the whole conversation or run, counted on the report's
/// model's row, or the report's model alone, so reports of several models
/// replace their own values (Claude's transcript sums per model). A
/// `Turn` is the same either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    Whole,
    ThisModel,
}

/// How the session that reported came to run its conversation: started it,
/// or continued it by `session/load` or `session/resume`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    New,
    Continued,
}

/// The conversation a report is about: the agent's name and title from
/// `initialize`, and the ACP session id.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConversationRef {
    pub agent: String,
    pub title: Option<String>,
    pub session: String,
}

/// Figures an agent reported for a conversation, of one kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiguresReport {
    pub conversation: ConversationRef,
    /// The session's profile (`SPAWN_AGENT.profile`), which the reducer
    /// doesn't hold: it reports none, and the core's shell names the
    /// session's as it applies the report.
    pub profile: Option<String>,
    pub origin: Origin,
    pub model: Option<String>,
    pub scope: Scope,
    pub kind: Kind,
    pub reported: Counted,
}

/// What a [`FiguresReport`] reports: counts, or a cost, which an agent
/// reports in one currency at a time and which is paid for one way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Counted {
    /// Figures with no cost among them. Boxed, so a report stays small.
    Counts(Box<Figures>),
    /// A cost, and how the agent was paid for when it reported it
    /// ([`billing_of`]; OpenSpec change `agents-billing-plan`, decision 3).
    Cost { currency: Currency, nano: Nano, billing: Billing },
}

impl Counted {
    /// Each figure reported, with how it was paid for and its value.
    fn entries(self) -> Vec<(Figure, Billing, u64)> {
        match self {
            Counted::Counts(figures) => {
                figures.counts().into_iter().map(|(figure, value)| (figure, Billing::Unknown, value)).collect()
            }
            Counted::Cost { currency, nano, billing } => vec![(Figure::Cost(currency), billing, nano.get())],
        }
    }
}

/// Whose limits a [`LimitsReport`] carries, which says the shape of its
/// value: closed (`types R1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LimitSource {
    /// Claude's `_meta["_claude/rateLimit"]` from `usage_update`.
    Claude,
    /// Codex's rollout `rate_limits`.
    Codex,
    /// ACP's quota snapshot (OpenSpec change `agents-quota-status`,
    /// decision 6): a `QuotaSnapshot`'s JSON. A process offering quota
    /// reports no other source; a later report from one that doesn't
    /// replaces it, as any report replaces the last.
    Quota,
}

impl LimitSource {
    const ALL: [LimitSource; 3] = [LimitSource::Claude, LimitSource::Codex, LimitSource::Quota];

    pub fn key(self) -> &'static str {
        match self {
            LimitSource::Claude => "claude",
            LimitSource::Codex => "codex",
            LimitSource::Quota => "quota",
        }
    }

    pub fn from_key(key: &str) -> Option<LimitSource> {
        LimitSource::ALL.into_iter().find(|source| source.key() == key)
    }

    /// The longest value of this source the ledger keeps, encoded, in
    /// bytes: a quota snapshot within the conversation's own bound
    /// ([`MAX_QUOTA`](crate::acp::limits::MAX_QUOTA)), the others within
    /// [`MAX_LIMITS_VALUE`](fold::MAX_LIMITS_VALUE).
    pub fn max_value(self) -> usize {
        match self {
            LimitSource::Claude | LimitSource::Codex => fold::MAX_LIMITS_VALUE,
            LimitSource::Quota => crate::acp::limits::MAX_QUOTA,
        }
    }
}

/// The limits a profile's agent last reported, as it sent them, and when
/// (unix seconds, the shell's wall clock): never computed or corrected
/// (design decision 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitsReport {
    /// As [`FiguresReport::profile`]: named by the core's shell.
    pub profile: Option<String>,
    pub agent: String,
    pub source: LimitSource,
    pub value: serde_json::Value,
    /// The reducer reads no clock and reports 0; the core's shell sets
    /// the wall clock's time as it applies the report.
    pub reported_at: u64,
}

/// How a profile's agent is paid for, as its process last reported its
/// login (OpenSpec change `agents-billing-plan`, decision 7): what a cost
/// it reports counts as, and the login's label and plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanReport {
    /// As [`FiguresReport::profile`]: named by the core's shell.
    pub profile: Option<String>,
    pub agent: String,
    pub billing: Billing,
    pub label: Option<String>,
    pub plan: Option<String>,
    /// As [`LimitsReport::reported_at`]: set by the core's shell.
    pub reported_at: u64,
}

/// What the reducer reports to the ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsageReport {
    Figures(FiguresReport),
    Limits(LimitsReport),
    Plan(PlanReport),
}

/// `text` cut to at most [`MAX_TEXT`] bytes at a character, with control
/// characters replaced, so what the ledger keeps is bounded and prints.
pub fn bounded(text: &str) -> String {
    let mut kept = String::new();
    for c in text.chars().map(|c| if c.is_control() { '\u{fffd}' } else { c }) {
        if kept.len() + c.len_utf8() > MAX_TEXT {
            break;
        }
        kept.push(c);
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_its_utc_midnight_to_the_next() {
        assert_eq!(Day::of(0), Day::new(0));
        assert_eq!(Day::of(86_399), Day::new(0));
        assert_eq!(Day::of(86_400), Day::new(1));
        // 2026-12-13T00:00:00Z, and the second before it.
        assert_eq!(Day::of(1_797_120_000), Day::new(20_800));
        assert_eq!(Day::of(1_797_119_999), Day::new(20_799));
        assert_eq!(Day::of(u64::MAX), Day::new(u32::MAX));
        assert_eq!(Day::new(5).minus(3), Day::new(2));
        assert_eq!(Day::new(5).minus(9), Day::new(0));
        assert!(DayKey::Before < DayKey::Day(Day::new(0)));
    }

    /// `agents-billing-plan`, decision 4.
    #[test]
    fn a_month_is_its_first_utc_day_to_its_last() {
        let month = |year, month| YearMonth::new(year, month).unwrap();
        // 2026-12-13 is day 20800.
        let december = month(2026, 12);
        assert_eq!(YearMonth::of(Day::new(20_800)), december);
        assert_eq!((december.first_day(), december.last_day()), (Day::new(20_788), Day::new(20_818)));
        let november = month(2026, 11);
        assert_eq!((november.first_day(), november.last_day()), (Day::new(20_758), Day::new(20_787)));
        assert_eq!(month(1970, 1).first_day(), Day::new(0));
        // Leap years, a century that isn't one, and one that is.
        for (year, days) in [(2024, 29), (2026, 28), (2100, 28), (2000, 29)] {
            let february = month(year, 2);
            assert_eq!(february.last_day().number() - february.first_day().number() + 1, days, "{year}");
        }
        // Every day is in its month, and the next month starts after it.
        for day in (0..60_000).chain([u32::MAX - 1, u32::MAX]) {
            let of = YearMonth::of(Day::new(day));
            assert_eq!(YearMonth::new(of.year, of.month), Some(of), "{day}");
            assert!(of.first_day() <= Day::new(day), "{day}");
            assert!(day > 60_000 || Day::new(day) <= of.last_day(), "{day}");
            assert_eq!(YearMonth::from_key(&of.key()), Some(of), "{day}");
        }
        assert_eq!(december.key(), "2026-12");
        for bad in ["", "2026", "2026-13", "2026-00", "2026-7", "1969-12", "-07", "2026-+7", "99999999999-01"] {
            assert_eq!(YearMonth::from_key(bad), None, "{bad:?}");
        }
        assert!(DayKey::Before < DayKey::Month(december) && DayKey::Month(december) < DayKey::Day(Day::new(0)));
    }

    /// Spec "Last month" and "A merged month".
    #[test]
    fn a_span_counts_the_days_and_the_whole_months_it_holds() {
        let span = |since: Option<u32>, until: Option<u32>| Span { since: since.map(Day::new), until: until.map(Day::new) };
        let november = span(Some(20_758), Some(20_787));
        for (day, counted) in [(20_757, false), (20_758, true), (20_787, true), (20_788, false)] {
            assert_eq!(november.counts(DayKey::Day(Day::new(day))), counted, "{day}");
        }
        let month = DayKey::Month(YearMonth::new(2026, 11).unwrap());
        assert!(november.counts(month));
        for part in [span(Some(20_759), Some(20_787)), span(Some(20_758), Some(20_786)), span(None, Some(20_786)), span(Some(20_759), None)] {
            assert!(!part.counts(month), "{part:?}");
        }
        assert!(span(None, Some(20_787)).counts(month) && span(Some(20_758), None).counts(month));
        assert!(Span::default().counts(DayKey::Before) && Span::default().counts(month));
        for part in [november, span(None, Some(30_000)), span(Some(0), None)] {
            assert!(!part.counts(DayKey::Before), "{part:?}");
        }
    }

    /// `agents-billing-plan`, decision 2's table; specs "The profile
    /// decides", "Nothing reported", "Automatic" and "Set by the profile".
    #[test]
    fn a_cost_is_paid_for_as_the_profile_says_else_as_the_login_is() {
        let login = |kind: &str| Login { kind: AccountKind::from(kind.to_owned()), ..Login::default() };
        let automatic = [
            ("subscription", Billing::Subscription),
            ("api_key", Billing::Billed),
            ("external", Billing::Billed),
            ("gateway", Billing::Billed),
            ("none", Billing::Unknown),
            ("unstated", Billing::Unknown),
            ("device", Billing::Unknown),
        ];
        for (kind, billing) in automatic {
            let login = login(kind);
            assert_eq!(billing_of(BillingSetting::Auto, Some(&login)), billing, "{kind}");
            assert_eq!(billing_of(BillingSetting::Api, Some(&login)), Billing::Billed, "{kind}");
            assert_eq!(billing_of(BillingSetting::Subscription, Some(&login)), Billing::Subscription, "{kind}");
        }
        assert_eq!(billing_of(BillingSetting::Auto, None), Billing::Unknown);
        assert_eq!(billing_of(BillingSetting::Api, None), Billing::Billed);
        assert_eq!(billing_of(BillingSetting::Subscription, None), Billing::Subscription);
    }

    #[test]
    fn a_reported_cost_is_whole_nanos_rounded_half_up() {
        let nano = |text| Nano::from_decimal(text).map(Nano::get);
        assert_eq!(nano("0.00903"), Some(9_030_000));
        assert_eq!(nano("0.00489"), Some(4_890_000));
        assert_eq!(nano("12"), Some(12_000_000_000));
        assert_eq!(nano("0"), Some(0));
        assert_eq!(nano("0.0000000005"), Some(1));
        assert_eq!(nano("0.00000000049"), Some(0));
        assert_eq!(nano("1.9999999995"), Some(2_000_000_000));
        assert_eq!(nano("1.5e-3"), Some(1_500_000));
        assert_eq!(nano("15E-4"), Some(1_500_000));
        assert_eq!(nano("2e2"), Some(200_000_000_000));
        assert_eq!(nano(".5"), Some(500_000_000));
        assert_eq!(nano("5."), Some(5_000_000_000));
        assert_eq!(nano("+1"), Some(1_000_000_000));
        assert_eq!(nano("1e-400"), Some(0));
        for bad in ["-1", "", ".", "1.2.3", "abc", "1e", "e5", "0x10", "1e99", "18446744073.709551616", " 1"] {
            assert_eq!(nano(bad), None, "{bad:?}");
        }
        assert_eq!(nano("18446744073.709551615"), Some(u64::MAX));
    }

    #[test]
    fn a_currency_is_a_short_printable_code() {
        assert_eq!(Currency::new("USD").map(|c| c.as_str().to_string()), Some("USD".into()));
        assert_eq!(Currency::new(""), None);
        assert_eq!(Currency::new("U\nSD"), None);
        assert_eq!(Currency::new(&"X".repeat(17)), None);
    }

    #[test]
    fn every_figure_has_a_key_and_unknown_keys_are_none() {
        let figures = [
            Figure::Input,
            Figure::Output,
            Figure::CacheRead,
            Figure::CacheWrite,
            Figure::Thinking,
            Figure::Requests,
            Figure::Turns,
            Figure::Credits,
            Figure::Premium,
            Figure::Cost(Currency::new("EUR").unwrap()),
        ];
        for figure in figures {
            assert_eq!(Figure::from_key(&figure.key()), Some(figure));
        }
        for unknown in ["audio", "cost:", "cost", ""] {
            assert_eq!(Figure::from_key(unknown), None, "{unknown:?}");
        }
    }

    #[test]
    fn absent_figures_stay_absent_and_a_reported_zero_is_zero() {
        // Only a cost is split by how it was paid for.
        let any = Billing::Unknown;
        let mut figures = Figures::default();
        assert!(figures.is_empty());
        figures.add(&Figure::Output, any, 0);
        assert_eq!(figures.output, Some(0));
        assert_eq!(figures.input, None);
        figures.take(&Figure::Input, any, 5);
        assert_eq!(figures.input, None);
        figures.add(&Figure::Input, any, 7);
        figures.take(&Figure::Input, any, 9);
        assert_eq!(figures.input, Some(0));
        let usd = Currency::new("USD").unwrap();
        let eur = Currency::new("EUR").unwrap();
        figures.add(&Figure::Cost(usd.clone()), Billing::Unknown, 5);
        figures.add(&Figure::Cost(eur.clone()), Billing::Unknown, 3);
        figures.add(&Figure::Cost(usd.clone()), Billing::Billed, 40);
        assert_eq!(figures.cost.of(Billing::Unknown), &BTreeMap::from([(eur.clone(), Nano(3)), (usd.clone(), Nano(5))]));
        let mut sum = Figures::default();
        sum.merge(&figures);
        sum.merge(&figures);
        assert_eq!((sum.input, sum.output, sum.thinking), (Some(0), Some(0), None));
        let costs: Vec<(Billing, &str, u64)> = sum.cost.iter().map(|(billing, currency, nano)| (billing, currency.as_str(), nano.get())).collect();
        assert_eq!(costs, [(Billing::Billed, "USD", 80), (Billing::Unknown, "EUR", 6), (Billing::Unknown, "USD", 10)]);
        assert_eq!(sum.get(&Figure::Cost(eur), Billing::Billed), None);
        // A cost alone is something reported.
        assert!(!Figures { cost: Costs::one(Billing::Subscription, "USD", 0), ..Figures::default() }.is_empty());
    }

    /// Design decision 4's table, per agent and figure.
    #[test]
    fn each_agents_figures_have_their_kind() {
        let agents = [None, Some(Source::Codex), Some(Source::Copilot), Some(Source::Claude)];
        for source in agents {
            // ACP's cumulative cost: Claude's starts again in a new
            // process (`claude-agent-acp-0.113.0-option-restore.log`;
            // capture U3, `claude-agent-acp-0.117.1-usage-cost-resume.log`
            // 0.0101 after 0.4553), and every other agent's is read as
            // ACP says.
            assert_eq!(kind_of(source, Reported::Cost), Meaning::RunTotal, "{source:?}");
            assert_eq!(kind_of(source, Reported::RolloutTotal), Meaning::ConversationTotal, "{source:?}");
            assert_eq!(kind_of(source, Reported::Records), Meaning::Records, "{source:?}");
            assert_eq!(kind_of(source, Reported::Turns), Meaning::Turn, "{source:?}");
        }
        // The turn's own: Claude's and Antigravity's (no source) rise and
        // fall between turns (`claude-agent-acp-0.115.1-air-edit-write.log`
        // 140708 then 94664), and so do Codex's
        // (`codex-acp-2.13.0-air-edit-write.log` 95113 then 41046).
        assert_eq!(kind_of(None, Reported::PromptUsage), Meaning::Turn);
        assert_eq!(kind_of(Some(Source::Codex), Reported::PromptUsage), Meaning::Turn);
        assert_eq!(kind_of(Some(Source::Claude), Reported::PromptUsage), Meaning::Turn);
        // Copilot's only grows within a process
        // (`copilot-1.0.117-usage-cost.log` 16661, 33466, 50415) and
        // starts again after a `session/load` in a new one (capture U2,
        // `copilot-1.0.125-usage-continue-load.log`).
        assert_eq!(kind_of(Some(Source::Copilot), Reported::PromptUsage), Meaning::RunTotal);
    }

    #[test]
    fn codexs_rollout_and_copilots_input_hold_the_cache_read() {
        for source in [None, Some(Source::Codex), Some(Source::Copilot)] {
            assert!(input_holds_cache(source, Reported::RolloutTotal));
            assert!(!input_holds_cache(source, Reported::Cost));
            assert!(!input_holds_cache(source, Reported::Turns));
        }
        assert!(input_holds_cache(Some(Source::Copilot), Reported::PromptUsage));
        assert!(input_holds_cache(Some(Source::Copilot), Reported::Records));
        assert!(!input_holds_cache(Some(Source::Codex), Reported::PromptUsage));
        assert!(!input_holds_cache(Some(Source::Claude), Reported::PromptUsage));
        assert!(!input_holds_cache(Some(Source::Claude), Reported::Records));
        assert!(!input_holds_cache(None, Reported::PromptUsage));
        // Codex's rollout: 14269 of which 11008 cached
        // (`codex-0.172.0-token-count.jsonl`), 3261 + 11008.
        let codex = token_figures(Some(14269), Some(5), Some(11008), Some(0), Some(0), true);
        assert_eq!((codex.input, codex.cache_read, codex.output, codex.thinking), (Some(3261), Some(11008), Some(5), Some(0)));
        let kept = token_figures(Some(2), Some(4), Some(18047), Some(25608), None, false);
        assert_eq!((kept.input, kept.cache_read, kept.cache_write, kept.thinking), (Some(2), Some(18047), Some(25608), None));
        assert_eq!(token_figures(Some(5), None, Some(9), None, None, true).input, Some(0));
        assert_eq!(token_figures(Some(5), None, None, None, None, true).input, Some(5));
        assert!(token_figures(None, None, None, None, None, true).is_empty());
    }

    #[test]
    fn premium_requests_are_thousandths() {
        assert_eq!(premium_milli(3.0), Some(3000));
        assert_eq!(premium_milli(0.33), Some(330));
        assert_eq!(premium_milli(0.0005), Some(1));
        assert_eq!(premium_milli(0.0), Some(0));
        for bad in [-1.0, f64::NAN, f64::INFINITY, 1e300] {
            assert_eq!(premium_milli(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_running_total_needs_its_run() {
        let run = Some(RunId(3));
        assert_eq!(Meaning::RunTotal.kind(run), Some(Kind::RunTotal(RunId(3))));
        assert_eq!(Meaning::RunTotal.kind(None), None);
        assert_eq!(Meaning::ConversationTotal.kind(None), Some(Kind::ConversationTotal));
        assert_eq!(Meaning::Turn.kind(run), Some(Kind::Turn));
        assert_eq!(Meaning::Records.kind(None), Some(Kind::Records));
    }

    #[test]
    fn limit_sources_have_keys() {
        for source in LimitSource::ALL {
            assert_eq!(LimitSource::from_key(source.key()), Some(source));
        }
        assert_eq!(LimitSource::Quota.key(), "quota");
        assert_eq!(LimitSource::from_key("gemini"), None);
    }

    #[test]
    fn kept_text_is_bounded_at_a_character_and_prints() {
        assert_eq!(bounded("claude-sonnet-5-5"), "claude-sonnet-5-5");
        assert_eq!(bounded("a\u{0}b\nc"), "a\u{fffd}b\u{fffd}c");
        let long = "é".repeat(MAX_TEXT);
        let cut = bounded(&long);
        assert!(cut.len() <= MAX_TEXT && cut.chars().all(|c| c == 'é'), "{}", cut.len());
    }
}
