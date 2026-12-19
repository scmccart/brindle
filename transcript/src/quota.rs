//! An agent account's limits (OpenSpec change `agents-quota-status`, design
//! decision 3): one closed model that every source of limits maps onto,
//! pools of meters with their window, used share, amounts, reset and
//! status, with the time they were read and where they came from. The
//! server fills a conversation's [`SessionDetails::quota`] from the agent's
//! ACP quota channel, and keeps the same snapshot as the ledger's limits;
//! the client reads both the same way.
//!
//! Pure: the parsers here take text and return values; the time a snapshot
//! was read is the server's, given as an argument.
//!
//! - **Used, not remaining** (D9.5): a meter's share is what is used, in
//!   tenths of a percent ([`Share`]), so Claude's 10.6 survives; it may
//!   pass 100% (usage over the limit).
//! - **Windows** are ACP's ISO 8601 durations, read once
//!   ([`WindowLength::parse`]); a length this model can't name keeps its
//!   text.
//! - **Times** are RFC 3339 read to epoch seconds once ([`parse_rfc3339`]).
//! - **Open values keep their words**: a pool state, meter status, unit or
//!   source this build doesn't know is `Other` and prints as sent, so a
//!   later reader's value never breaks a client of this one.
//!
//! [`SessionDetails::quota`]: crate::SessionDetails::quota

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::DecodeError;

/// What one of an agent's accounts allowed and used, as one source last
/// read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaSnapshot {
    pub source: QuotaSource,
    /// Epoch seconds: the server's wall clock when it received or read the
    /// snapshot.
    pub observed_at: u64,
    pub pools: Vec<QuotaPool>,
    /// The snapshot's other keys, `_meta` included, as sent. Left out when
    /// empty.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
    /// Pools, meters or keys left out past a bound or unreadable. Left out
    /// when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub omitted: u32,
}

impl QuotaSnapshot {
    /// The snapshot `value` encodes, as a conversation or the ledger
    /// carries it; a value of another shape is a [`DecodeError`], never a
    /// panic (`railway R5`).
    pub fn from_value(value: &Value) -> Result<QuotaSnapshot, DecodeError> {
        serde_json::from_value(value.clone()).map_err(|error| DecodeError::new(format!("bad quota snapshot: {error}")))
    }

    /// The snapshot as JSON.
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// The pool named `id`, if the snapshot has it.
    pub fn pool(&self, id: &str) -> Option<&QuotaPool> {
        self.pools.iter().find(|pool| pool.id == id)
    }
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// Which reader a snapshot came from. Every reader's value is declared here
/// (design decision 3); any other text, a later reader's, reads as
/// `Other` and prints as sent.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum QuotaSource {
    /// The agent's ACP quota channel (`quota/status`, `quota/status_update`).
    Acp,
    /// Antigravity's `agy usage --json` (`agents-usage-antigravity`).
    AgyCli,
    Other(String),
}

impl QuotaSource {
    pub fn as_str(&self) -> &str {
        match self {
            QuotaSource::Acp => "acp",
            QuotaSource::AgyCli => "agy_cli",
            QuotaSource::Other(text) => text,
        }
    }
}

impl From<String> for QuotaSource {
    fn from(text: String) -> Self {
        match text.as_str() {
            "acp" => QuotaSource::Acp,
            "agy_cli" => QuotaSource::AgyCli,
            _ => QuotaSource::Other(text),
        }
    }
}

impl From<QuotaSource> for String {
    fn from(source: QuotaSource) -> Self {
        source.as_str().to_string()
    }
}

/// A set of meters the agent counts together (ACP's `QuotaPool`): Claude's
/// plan, one model's weekly window, extra usage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaPool {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "PoolState::is_unstated")]
    pub state: PoolState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub meters: Vec<QuotaMeter>,
    /// The pool's other keys, `_meta` included, as sent.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

/// Whether a pool can be drawn on, as the agent said.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum PoolState {
    Available,
    Exhausted,
    Unavailable,
    /// The agent didn't say.
    #[default]
    Unstated,
    /// A state this build doesn't know, as sent: read as `Unstated` for
    /// warnings, printed as sent.
    Other(String),
}

impl PoolState {
    pub fn is_unstated(&self) -> bool {
        matches!(self, PoolState::Unstated)
    }

    /// ACP's word for a state, or `Other`; absent is `Unstated`.
    pub fn from_acp(text: &str) -> PoolState {
        match text {
            "available" => PoolState::Available,
            "exhausted" => PoolState::Exhausted,
            "unavailable" => PoolState::Unavailable,
            _ => PoolState::Other(text.to_string()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            PoolState::Available => "available",
            PoolState::Exhausted => "exhausted",
            PoolState::Unavailable => "unavailable",
            PoolState::Unstated => "unstated",
            PoolState::Other(text) => text,
        }
    }
}

impl From<String> for PoolState {
    fn from(text: String) -> Self {
        match text.as_str() {
            "unstated" => PoolState::Unstated,
            _ => PoolState::from_acp(&text),
        }
    }
}

impl From<PoolState> for String {
    fn from(state: PoolState) -> Self {
        state.as_str().to_string()
    }
}

/// One limit of a pool (ACP's `QuotaMeter`): its window, how much of it is
/// used, and when it resets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaMeter {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "WindowLength::is_unstated")]
    pub window: WindowLength,
    /// The share used, as the agent stated it or from its amounts
    /// ([`Share::of_amounts`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<Share>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amounts: Option<Amounts>,
    /// Epoch seconds; `None` when not stated or unreadable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
    #[serde(default, skip_serializing_if = "MeterStatus::is_unstated")]
    pub status: MeterStatus,
    /// The meter's other keys, `_meta` included, as sent.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
}

/// How long a meter's window is (ACP's ISO 8601 `window`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum WindowLength {
    /// A length in minutes: hours, days and weeks.
    Minutes(u64),
    /// A length in calendar months: months and years.
    Months(u32),
    /// The agent didn't say.
    #[default]
    Unstated,
    /// A duration this model can't name, as sent.
    Other(String),
}

impl WindowLength {
    pub fn is_unstated(&self) -> bool {
        matches!(self, WindowLength::Unstated)
    }

    /// An ISO 8601 duration: weeks, days, hours, minutes and whole minutes
    /// of seconds as minutes (`PT5H` 300, `P7D` 10080, `P1W` 10080,
    /// `PT90M` 90), months and years alone as months (`P1M` 1, `P1Y` 12);
    /// an empty text is unstated, and anything else, a zero length or one
    /// mixing months with days included, keeps its text.
    pub fn parse(text: &str) -> WindowLength {
        if text.is_empty() {
            return WindowLength::Unstated;
        }
        parse_duration(text).unwrap_or_else(|| WindowLength::Other(text.to_string()))
    }

    /// The ISO 8601 text of a length: days or hours when whole, else
    /// minutes; months as months.
    pub fn text(&self) -> String {
        match self {
            WindowLength::Minutes(minutes) if *minutes % 1440 == 0 => format!("P{}D", minutes / 1440),
            WindowLength::Minutes(minutes) if *minutes % 60 == 0 => format!("PT{}H", minutes / 60),
            WindowLength::Minutes(minutes) => format!("PT{minutes}M"),
            WindowLength::Months(months) => format!("P{months}M"),
            WindowLength::Unstated => String::new(),
            WindowLength::Other(text) => text.clone(),
        }
    }
}

/// The length an ISO 8601 duration names, or `None` for one this model
/// can't name.
fn parse_duration(text: &str) -> Option<WindowLength> {
    let rest = text.strip_prefix('P')?;
    let (date, time) = match rest.split_once('T') {
        Some((date, time)) if !time.is_empty() => (date, Some(time)),
        Some(_) => return None,
        None => (rest, None),
    };
    let mut months: u64 = 0;
    let mut minutes: u64 = 0;
    let mut seconds: u64 = 0;
    for (count, unit) in components(date)? {
        match unit {
            'Y' => months = months.checked_add(count.checked_mul(12)?)?,
            'M' => months = months.checked_add(count)?,
            'W' => minutes = minutes.checked_add(count.checked_mul(10_080)?)?,
            'D' => minutes = minutes.checked_add(count.checked_mul(1_440)?)?,
            _ => return None,
        }
    }
    for (count, unit) in time.map(components).unwrap_or(Some(Vec::new()))? {
        match unit {
            'H' => minutes = minutes.checked_add(count.checked_mul(60)?)?,
            'M' => minutes = minutes.checked_add(count)?,
            'S' => seconds = seconds.checked_add(count)?,
            _ => return None,
        }
    }
    if !seconds.is_multiple_of(60) {
        return None;
    }
    minutes = minutes.checked_add(seconds / 60)?;
    match (months, minutes) {
        (0, 0) => None,
        (0, minutes) => Some(WindowLength::Minutes(minutes)),
        (months, 0) => Some(WindowLength::Months(u32::try_from(months).ok()?)),
        (_, _) => None,
    }
}

/// A duration part's `nU` components, in order, each unit once; `None` for
/// any other text.
fn components(text: &str) -> Option<Vec<(u64, char)>> {
    let mut parts: Vec<(u64, char)> = Vec::new();
    let mut digits = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            if digits.is_empty() || parts.iter().any(|(_, unit)| *unit == c) {
                return None;
            }
            parts.push((digits.parse().ok()?, c));
            digits.clear();
        }
    }
    digits.is_empty().then_some(parts)
}

impl From<String> for WindowLength {
    fn from(text: String) -> Self {
        WindowLength::parse(&text)
    }
}

impl From<WindowLength> for String {
    fn from(window: WindowLength) -> Self {
        window.text()
    }
}

/// A share used, in tenths of a percent: 106 is 10.6%. It may pass 1000
/// (usage over the limit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Share(u32);

impl Share {
    pub const fn from_tenths(tenths: u32) -> Share {
        Share(tenths)
    }

    pub fn tenths(self) -> u32 {
        self.0
    }

    /// The whole percent, rounded down (`10.6` is 10).
    pub fn percent(self) -> u32 {
        self.0 / 10
    }

    /// ACP's `usedPercent`, rounded to a tenth; `None` for a negative or
    /// non-finite one.
    pub fn of_percent(percent: f64) -> Option<Share> {
        let tenths = (percent * 10.0).round();
        (tenths.is_finite() && tenths >= 0.0).then(|| Share(if tenths >= f64::from(u32::MAX) { u32::MAX } else { tenths as u32 }))
    }

    /// The share used of a window a source states as what is left (the
    /// one conversion from a remaining fraction, Antigravity's
    /// `remaining_fraction`, OpenSpec change `agents-usage-antigravity`,
    /// design decision 3): 1 less `remaining`, in tenths of a percent
    /// rounded half up, clamped to 0–100%; `None` for a fraction that
    /// isn't a finite number.
    pub fn of_remaining(remaining: f64) -> Option<Share> {
        if !remaining.is_finite() {
            return None;
        }
        let tenths = ((1.0 - remaining.clamp(0.0, 1.0)) * 1000.0 + 0.5).floor();
        Some(Share(tenths.clamp(0.0, 1000.0) as u32))
    }

    /// The share `used` is of `limit` (the one conversion from amounts to a
    /// share), rounded to a tenth; `None` without a positive limit.
    pub fn of_amounts(used: Nano, limit: Nano) -> Option<Share> {
        if limit.0 == 0 {
            return None;
        }
        let tenths = (u128::from(used.0) * 1000 + u128::from(limit.0) / 2) / u128::from(limit.0);
        Some(Share(u32::try_from(tenths).unwrap_or(u32::MAX)))
    }
}

/// An amount in whole billionths of its unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Nano(u64);

impl Nano {
    pub const fn new(nano: u64) -> Nano {
        Nano(nano)
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

/// A meter's amounts in its unit, each absent when not stated. An amount
/// is never kept without its unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Amounts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_nano: Option<Nano>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_nano: Option<Nano>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_nano: Option<Nano>,
    pub unit: Unit,
}

/// What a meter's amounts count (ACP's `unit`): a currency's ISO 4217 code,
/// requests, or another unit as sent.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Unit {
    Currency(String),
    Requests,
    Other(String),
}

impl Unit {
    /// ACP's `unit`: three capital letters are a currency (`USD`).
    pub fn parse(text: &str) -> Unit {
        if text == "requests" {
            Unit::Requests
        } else if text.len() == 3 && text.bytes().all(|byte| byte.is_ascii_uppercase()) {
            Unit::Currency(text.to_string())
        } else {
            Unit::Other(text.to_string())
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Unit::Currency(code) => code,
            Unit::Requests => "requests",
            Unit::Other(text) => text,
        }
    }
}

impl From<String> for Unit {
    fn from(text: String) -> Self {
        Unit::parse(&text)
    }
}

impl From<Unit> for String {
    fn from(unit: Unit) -> Self {
        unit.as_str().to_string()
    }
}

/// Where a meter stands, as the agent said.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum MeterStatus {
    Ok,
    Warning,
    Exceeded,
    /// The agent didn't say.
    #[default]
    Unstated,
    /// A status this build doesn't know, as sent: read as `Unstated` for
    /// warnings, printed as sent.
    Other(String),
}

impl MeterStatus {
    pub fn is_unstated(&self) -> bool {
        matches!(self, MeterStatus::Unstated)
    }

    /// ACP's word for a status, or `Other`; absent is `Unstated`.
    pub fn from_acp(text: &str) -> MeterStatus {
        match text {
            "ok" => MeterStatus::Ok,
            "warning" => MeterStatus::Warning,
            "exceeded" => MeterStatus::Exceeded,
            _ => MeterStatus::Other(text.to_string()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            MeterStatus::Ok => "ok",
            MeterStatus::Warning => "warning",
            MeterStatus::Exceeded => "exceeded",
            MeterStatus::Unstated => "unstated",
            MeterStatus::Other(text) => text,
        }
    }
}

impl From<String> for MeterStatus {
    fn from(text: String) -> Self {
        match text.as_str() {
            "unstated" => MeterStatus::Unstated,
            _ => MeterStatus::from_acp(&text),
        }
    }
}

impl From<MeterStatus> for String {
    fn from(status: MeterStatus) -> Self {
        status.as_str().to_string()
    }
}

impl fmt::Display for WindowLength {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text())
    }
}

/// An RFC 3339 time (`2026-12-18T07:10:00.000Z`, `2026-12-18T09:10:00+02:00`)
/// in epoch seconds, a fraction dropped; `None` for any other text or a
/// time before 1970.
pub fn parse_rfc3339(text: &str) -> Option<u64> {
    let bytes = text.as_bytes();
    if bytes.len() < 20 || !text.is_ascii() {
        return None;
    }
    let number = |from: usize, to: usize| -> Option<i64> {
        let part = text.get(from..to)?;
        part.bytes().all(|byte| byte.is_ascii_digit()).then(|| part.parse().ok())?
    };
    let separators = bytes[4] == b'-' && bytes[7] == b'-' && matches!(bytes[10], b'T' | b't' | b' ') && bytes[13] == b':' && bytes[16] == b':';
    if !separators {
        return None;
    }
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    let mut rest = &text[19..];
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        rest = &fraction[digits..];
    }
    let offset = match rest {
        "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let (hours, minutes) = rest.get(1..)?.split_once(':')?;
            let two_digits = |part: &str| -> Option<i64> {
                (part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit())).then(|| part.parse().ok())?
            };
            let hours = two_digits(hours).filter(|hours| *hours < 24)?;
            let minutes = two_digits(minutes).filter(|minutes| *minutes < 60)?;
            sign * (hours * 3600 + minutes * 60)
        }
    };
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => return None,
    };
    if day < 1 || day > days_in_month || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let seconds = days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second - offset;
    u64::try_from(seconds).ok()
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's
/// `days_from_civil`).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn iso_durations_are_minutes_or_months() {
        assert_eq!(WindowLength::parse("PT5H"), WindowLength::Minutes(300));
        assert_eq!(WindowLength::parse("P7D"), WindowLength::Minutes(10_080));
        assert_eq!(WindowLength::parse("P30D"), WindowLength::Minutes(43_200));
        assert_eq!(WindowLength::parse("P1M"), WindowLength::Months(1));
        assert_eq!(WindowLength::parse("PT90M"), WindowLength::Minutes(90));
        assert_eq!(WindowLength::parse("P1W"), WindowLength::Minutes(10_080));
        assert_eq!(WindowLength::parse("P1Y"), WindowLength::Months(12));
        assert_eq!(WindowLength::parse("P1DT12H"), WindowLength::Minutes(2_160));
        assert_eq!(WindowLength::parse("PT3600S"), WindowLength::Minutes(60));
        assert_eq!(WindowLength::parse(""), WindowLength::Unstated);
        for odd in ["P1M2D", "PT0M", "P", "PT", "5h", "P1.5D", "PT30S", "P1H", "PT1D", "P2D3D", "weekly", "P99999999999999999999D"] {
            assert_eq!(WindowLength::parse(odd), WindowLength::Other(odd.into()), "{odd}");
        }
    }

    #[test]
    fn a_window_encodes_as_its_iso_text_and_reads_back() {
        for (window, text) in [
            (WindowLength::Minutes(300), "PT5H"),
            (WindowLength::Minutes(10_080), "P7D"),
            (WindowLength::Minutes(90), "PT90M"),
            (WindowLength::Months(1), "P1M"),
            (WindowLength::Other("P1M2D".into()), "P1M2D"),
        ] {
            assert_eq!(window.text(), text);
            assert_eq!(WindowLength::parse(text), window);
            assert_eq!(serde_json::to_value(&window).unwrap(), json!(text));
        }
    }

    #[test]
    fn rfc3339_times_read_to_epoch_seconds() {
        // 2026-12-18T07:10:00Z.
        assert_eq!(parse_rfc3339("2026-12-18T07:10:00.000Z"), Some(1_797_577_800));
        assert_eq!(parse_rfc3339("2026-12-18T07:10:00Z"), Some(1_797_577_800));
        assert_eq!(parse_rfc3339("2026-12-18T09:10:00+02:00"), Some(1_797_577_800));
        assert_eq!(parse_rfc3339("2026-12-18T02:10:00.5-05:00"), Some(1_797_577_800));
        assert_eq!(parse_rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_rfc3339("2028-02-29T00:00:00Z"), Some(1_835_395_200));
        for bad in [
            "",
            "soon",
            "2026-12-18",
            "2026-12-18T07:10:00",
            "2026-12-18T07:10:00+0200",
            "2026-13-18T07:10:00Z",
            "2026-02-30T07:10:00Z",
            "2026-12-18T25:10:00Z",
            "1969-12-31T23:59:59Z",
            "2026-12-18T07:10:00.Z",
            "2026-12-18T07:10:00Zjunk",
            "2026-12-1８T07:10:00Z",
        ] {
            assert_eq!(parse_rfc3339(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_share_keeps_tenths_and_may_pass_the_limit() {
        assert_eq!(Share::of_percent(10.6), Some(Share::from_tenths(106)));
        assert_eq!(Share::of_percent(10.6).map(Share::percent), Some(10));
        assert_eq!(Share::of_percent(120.0), Some(Share::from_tenths(1200)));
        assert_eq!(Share::of_percent(0.0), Some(Share::from_tenths(0)));
        assert_eq!(Share::of_percent(-1.0), None);
        assert_eq!(Share::of_percent(f64::NAN), None);
        assert_eq!(Share::of_percent(1e300), Some(Share::from_tenths(u32::MAX)));
    }

    #[test]
    fn a_share_from_amounts_is_used_over_limit() {
        let nano = |units: u64| Nano::new(units * 1_000_000_000);
        assert_eq!(Share::of_amounts(Nano::new(12_400_000_000), nano(50)), Some(Share::from_tenths(248)));
        assert_eq!(Share::of_amounts(nano(75), nano(50)), Some(Share::from_tenths(1500)));
        assert_eq!(Share::of_amounts(nano(0), nano(50)), Some(Share::from_tenths(0)));
        assert_eq!(Share::of_amounts(nano(1), Nano::new(0)), None);
    }

    #[test]
    fn a_share_from_what_is_left_is_the_rest_clamped() {
        assert_eq!(Share::of_remaining(0.7), Some(Share::from_tenths(300)));
        assert_eq!(Share::of_remaining(0.25), Some(Share::from_tenths(750)));
        assert_eq!(Share::of_remaining(1.0), Some(Share::from_tenths(0)));
        assert_eq!(Share::of_remaining(0.0), Some(Share::from_tenths(1000)));
        // Half a tenth rounds up: 0.26821… left is 73.2% used.
        assert_eq!(Share::of_remaining(0.268_211_901_187_896_73), Some(Share::from_tenths(732)));
        assert_eq!(Share::of_remaining(0.9994), Some(Share::from_tenths(1)));
        assert_eq!(Share::of_remaining(1.2), Some(Share::from_tenths(0)));
        assert_eq!(Share::of_remaining(-0.1), Some(Share::from_tenths(1000)));
        assert_eq!(Share::of_remaining(f64::NAN), None);
        assert_eq!(Share::of_remaining(f64::INFINITY), None);
    }

    #[test]
    fn an_agy_snapshot_round_trips_with_its_source() {
        let snapshot = QuotaSnapshot {
            source: QuotaSource::AgyCli,
            observed_at: 1_797_570_000,
            pools: vec![QuotaPool {
                id: "Gemini Models".into(),
                label: Some("Gemini Models".into()),
                description: None,
                url: None,
                state: PoolState::Available,
                meters: vec![QuotaMeter {
                    id: "gemini-5h".into(),
                    label: Some("Five Hour Limit Remaining".into()),
                    window: WindowLength::Minutes(300),
                    share: Share::of_remaining(0.7),
                    amounts: None,
                    resets_at: Some(1_797_577_800),
                    status: MeterStatus::Unstated,
                    extra: Map::from_iter([("description".to_string(), json!("You have used some of your 5-hour limit."))]),
                }],
                extra: Map::new(),
            }],
            extra: Map::new(),
            omitted: 0,
        };
        let value = snapshot.to_value();
        assert_eq!(value["source"], json!("agy_cli"));
        assert_eq!(QuotaSnapshot::from_value(&value), Ok(snapshot));
    }

    #[test]
    fn units_are_currencies_requests_or_as_sent() {
        assert_eq!(Unit::parse("USD"), Unit::Currency("USD".into()));
        assert_eq!(Unit::parse("requests"), Unit::Requests);
        assert_eq!(Unit::parse("tokens"), Unit::Other("tokens".into()));
        assert_eq!(Unit::parse("usd"), Unit::Other("usd".into()));
    }

    fn snapshot() -> QuotaSnapshot {
        QuotaSnapshot {
            source: QuotaSource::Acp,
            observed_at: 1_797_570_000,
            pools: vec![
                QuotaPool {
                    id: "plan".into(),
                    label: Some("Plan usage".into()),
                    description: None,
                    url: Some("https://claude.ai/settings/usage".into()),
                    state: PoolState::Available,
                    meters: vec![QuotaMeter {
                        id: "five_hour".into(),
                        label: Some("5-hour limit".into()),
                        window: WindowLength::Minutes(300),
                        share: Some(Share::from_tenths(106)),
                        amounts: None,
                        resets_at: Some(1_797_577_800),
                        status: MeterStatus::Ok,
                        extra: Map::from_iter([("_meta".to_string(), json!({"x": 1})), ("tier".to_string(), json!("pro"))]),
                    }],
                    extra: Map::new(),
                },
                QuotaPool {
                    id: "extra_usage".into(),
                    label: Some("Extra usage".into()),
                    description: Some("Disabled by your organization".into()),
                    url: None,
                    state: PoolState::Unavailable,
                    meters: Vec::new(),
                    extra: Map::new(),
                },
            ],
            extra: Map::new(),
            omitted: 0,
        }
    }

    #[test]
    fn a_snapshot_round_trips_through_json() {
        let snapshot = snapshot();
        let value = snapshot.to_value();
        assert_eq!(value["pools"][0]["meters"][0]["window"], json!("PT5H"));
        assert_eq!(value["pools"][0]["meters"][0]["share"], json!(106));
        assert!(value["pools"][1].get("meters").is_none(), "{value}");
        assert_eq!(QuotaSnapshot::from_value(&value), Ok(snapshot));
    }

    #[test]
    fn a_later_readers_source_and_values_decode_as_other() {
        let mut value = snapshot().to_value();
        value["source"] = json!("agy_cli");
        assert_eq!(QuotaSnapshot::from_value(&value).map(|s| s.source), Ok(QuotaSource::AgyCli));
        value["source"] = json!("copilot_cli");
        value["pools"][0]["state"] = json!("paused");
        value["pools"][0]["meters"][0]["status"] = json!("throttled");
        let read = QuotaSnapshot::from_value(&value).unwrap();
        assert_eq!(read.source, QuotaSource::Other("copilot_cli".into()));
        assert_eq!(read.pools[0].state, PoolState::Other("paused".into()));
        assert_eq!(read.pools[0].meters[0].status, MeterStatus::Other("throttled".into()));
        assert_eq!(QuotaSnapshot::from_value(&read.to_value()), Ok(read));
    }

    #[test]
    fn a_snapshot_of_another_shape_is_a_decode_error() {
        for bad in [json!("busy"), json!({"source": "acp"}), json!({"source": "acp", "observed_at": -1, "pools": []}), json!(null)] {
            assert!(QuotaSnapshot::from_value(&bad).is_err(), "{bad}");
        }
    }
}
