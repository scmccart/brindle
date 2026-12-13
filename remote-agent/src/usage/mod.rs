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
//! - `query`: the totals since a day, by profile, agent and model (decision
//!   11);
//! - `file`: the ledger file's encoding and decoding (format 1) and where
//!   it goes (decision 2).
//!
//! A Band 2 helper module beside `acp` and `agent_files` (`ports R15`):
//! `acp` and `server` name it, and it names neither, taking the agent's
//! name, the profile and the conversation as plain values.

pub mod file;
pub mod fold;
pub mod query;

use std::collections::BTreeMap;

use brindle_remote_protocol::serde_json;

use fold::Ledger;

/// Seconds in a day.
const DAY_SECONDS: u64 = 86_400;

/// The longest text the ledger keeps (a profile, an agent's name or title,
/// a model, a session id), in bytes, cut at a character: bounded, so a
/// reply's rows stay within a frame.
pub const MAX_TEXT: usize = 256;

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

/// A row's day: a UTC day, or before every day kept apart, where the rows
/// past the bound are merged (design decision 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DayKey {
    Before,
    Day(Day),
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

/// A set of figures, each absent when nothing reported it: absent is not
/// zero (`types R7`). Costs are kept per currency.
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
    pub cost: BTreeMap<Currency, Nano>,
}

impl Figures {
    /// The value of `figure`, if reported.
    pub fn get(&self, figure: &Figure) -> Option<u64> {
        match figure {
            Figure::Cost(currency) => self.cost.get(currency).map(|nano| nano.get()),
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

    /// Adds `amount` to `figure`, which is then reported even when
    /// `amount` is 0.
    pub fn add(&mut self, figure: &Figure, amount: u64) {
        let value = self.get(figure).unwrap_or(0).saturating_add(amount);
        self.set(figure, value);
    }

    /// Takes `amount` from `figure`, not below 0; a figure taken to 0
    /// stays reported, and an absent one stays absent.
    pub fn take(&mut self, figure: &Figure, amount: u64) {
        if let Some(value) = self.get(figure) {
            self.set(figure, value.saturating_sub(amount));
        }
    }

    fn set(&mut self, figure: &Figure, value: u64) {
        let slot = match figure {
            Figure::Cost(currency) => {
                self.cost.insert(currency.clone(), Nano(value));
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

    /// Every reported figure with its value, in [`Figure`]'s order.
    pub fn entries(&self) -> Vec<(Figure, u64)> {
        let plain = [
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
        plain
            .into_iter()
            .filter_map(|figure| self.get(&figure).map(|value| (figure, value)))
            .chain(self.cost.iter().map(|(currency, nano)| (Figure::Cost(currency.clone()), nano.get())))
            .collect()
    }

    /// Adds every figure `other` reports.
    pub fn merge(&mut self, other: &Figures) {
        for (figure, value) in other.entries() {
            self.add(&figure, value);
        }
    }

    /// Whether no figure is reported.
    pub fn is_empty(&self) -> bool {
        self.entries().is_empty()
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
    pub profile: Option<String>,
    pub origin: Origin,
    pub model: Option<String>,
    pub scope: Scope,
    pub kind: Kind,
    pub figures: Figures,
}

/// Whose limits a [`LimitsReport`] carries, which says the shape of its
/// value: closed (`types R1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LimitSource {
    /// Claude's `_meta["_claude/rateLimit"]` from `usage_update`.
    Claude,
    /// Codex's rollout `rate_limits`.
    Codex,
}

impl LimitSource {
    pub fn key(self) -> &'static str {
        match self {
            LimitSource::Claude => "claude",
            LimitSource::Codex => "codex",
        }
    }

    pub fn from_key(key: &str) -> Option<LimitSource> {
        [LimitSource::Claude, LimitSource::Codex].into_iter().find(|source| source.key() == key)
    }
}

/// The limits a profile's agent last reported, as it sent them, and when
/// (unix seconds, the shell's wall clock): never computed or corrected
/// (design decision 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitsReport {
    pub profile: Option<String>,
    pub agent: String,
    pub source: LimitSource,
    pub value: serde_json::Value,
    pub reported_at: u64,
}

/// What the reducer reports to the ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsageReport {
    Figures(FiguresReport),
    Limits(LimitsReport),
}

/// `text` cut to at most [`MAX_TEXT`] bytes at a character, with control
/// characters replaced, so what the ledger keeps is bounded and prints.
fn bounded(text: &str) -> String {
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
        let mut figures = Figures::default();
        assert!(figures.is_empty());
        figures.add(&Figure::Output, 0);
        assert_eq!(figures.output, Some(0));
        assert_eq!(figures.input, None);
        figures.take(&Figure::Input, 5);
        assert_eq!(figures.input, None);
        figures.add(&Figure::Input, 7);
        figures.take(&Figure::Input, 9);
        assert_eq!(figures.input, Some(0));
        let usd = Currency::new("USD").unwrap();
        let eur = Currency::new("EUR").unwrap();
        figures.add(&Figure::Cost(usd.clone()), 5);
        figures.add(&Figure::Cost(eur.clone()), 3);
        assert_eq!(figures.cost, BTreeMap::from([(eur.clone(), Nano(3)), (usd.clone(), Nano(5))]));
        let mut sum = Figures::default();
        sum.merge(&figures);
        sum.merge(&figures);
        assert_eq!((sum.input, sum.output, sum.thinking), (Some(0), Some(0), None));
        assert_eq!(sum.get(&Figure::Cost(usd)), Some(10));
        assert_eq!(sum.get(&Figure::Cost(eur)), Some(6));
    }

    #[test]
    fn limit_sources_have_keys() {
        for source in [LimitSource::Claude, LimitSource::Codex] {
            assert_eq!(LimitSource::from_key(source.key()), Some(source));
        }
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
