//! The account's limits (OpenSpec change `agents-usage-claude`): the
//! windows an agent's provider counts its use in (five hours, a week, …),
//! how much of each is used and when it resets, and which one the row
//! under the prompt input shows.
//!
//! The model names no agent (decision 1): `claude_limits` fills it from
//! Claude's `_meta["_claude/rateLimit"]`, and `codex_limits` from Codex's
//! `rate_limits` as the server read them (OpenSpec change
//! `agents-usage-codex`). Pure: values and `now` in, a note out (`fcis R2`).

use super::ChatModel;
use super::quota::{ZoneLimits, limits_of, stale_note, zone_windows};
use super::usage::{HIGH_USAGE_PERCENT, UsageLevel};
use crate::agent::transcript::{OptionCategory, OptionControl};

/// A moment as whole seconds since the Unix epoch: a window's reset, or
/// the caller's `now`. Its own type, so a reset time meets neither a token
/// count nor a `Duration` without a named conversion (`types R5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct EpochSeconds(pub u64);

/// The fraction of a window used, in integer parts per million, so ordering
/// and rounding down are exact. At least 0; more than 1 is kept, a window
/// past its limit reading over 100%.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Share(u64);

const PER_MILLION: u64 = 1_000_000;

impl Share {
    /// The share a fraction sent by the agent reads as: rounded to the
    /// nearest millionth (so `0.81` is 81% exactly), a negative one as
    /// none used; `None` for a value that is no number at all.
    pub fn from_fraction(fraction: f64) -> Option<Self> {
        if !fraction.is_finite() {
            return None;
        }
        // `as` saturates: a huge share reads as `u64::MAX` millionths.
        Some(Self((fraction.max(0.0) * PER_MILLION as f64).round() as u64))
    }

    /// The share a quota meter's tenths of a percent read as (OpenSpec
    /// change `agents-quota-status`): exact, 106 tenths being 10.6%.
    pub fn of_tenths(tenths: u32) -> Self {
        Self(u64::from(tenths) * (PER_MILLION / 1_000))
    }

    /// The share as a percentage, rounded down.
    pub fn percent(self) -> u64 {
        self.0 / (PER_MILLION / 100)
    }
}

/// A window's name as the agent sent it, such as `five_hour`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowName(pub String);

/// What the agent says of a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowStatus {
    /// Within the limit, no warning.
    Allowed,
    /// Near the limit (Claude's `allowed_warning`).
    Warning,
    /// The limit is reached.
    Rejected,
    /// A status this build doesn't know, kept by name; it warns.
    Other(String),
}

impl WindowStatus {
    fn parse(word: &str) -> Self {
        match word {
            "allowed" => Self::Allowed,
            "allowed_warning" => Self::Warning,
            "rejected" => Self::Rejected,
            other => Self::Other(other.to_string()),
        }
    }

    /// The status in the dump: `allowed`, `warning`, `rejected` or
    /// `other:NAME`.
    pub fn word(&self) -> String {
        match self {
            Self::Allowed => "allowed".into(),
            Self::Warning => "warning".into(),
            Self::Rejected => "rejected".into(),
            Self::Other(name) => format!("other:{name}"),
        }
    }
}

/// One window the agent counts use in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitWindow {
    pub name: WindowName,
    /// How much of it is used; `None` when the agent sent no number.
    pub used: Option<Share>,
    /// When it resets; `None` when the agent sent no time.
    pub resets_at: Option<EpochSeconds>,
    /// What the agent says of it. A window sent without a status reads as
    /// `Allowed`, so only its share can make it warn.
    pub status: WindowStatus,
    /// How long it is, in minutes, when the agent says (Codex's
    /// `window_minutes`; Claude names its windows instead).
    pub minutes: Option<u64>,
}

const MINUTES_PER_HOUR: u64 = 60;
const MINUTES_PER_DAY: u64 = 24 * MINUTES_PER_HOUR;
const MINUTES_PER_WEEK: u64 = 7 * MINUTES_PER_DAY;

impl LimitWindow {
    /// The window as it reads under the prompt input (OpenSpec change
    /// `agents-usage-codex`, decision 8): by its length when it says one
    /// (`Week` for 10080 minutes, whole hours under a day as `Nh`, whole
    /// days as `Nd`), else by its name (`five_hour` as `5h`, `seven_day`
    /// as `Week`), else the name as sent.
    pub fn short(&self) -> String {
        match self.minutes {
            Some(MINUTES_PER_WEEK) => return "Week".into(),
            Some(minutes) if minutes > 0 && minutes < MINUTES_PER_DAY && minutes % MINUTES_PER_HOUR == 0 => {
                return format!("{}h", minutes / MINUTES_PER_HOUR);
            }
            Some(minutes) if minutes > 0 && minutes % MINUTES_PER_DAY == 0 => return format!("{}d", minutes / MINUTES_PER_DAY),
            Some(_) | None => {}
        }
        match self.name.0.as_str() {
            "five_hour" => "5h".into(),
            "seven_day" => "Week".into(),
            name => name.into(),
        }
    }
}

/// What the agent says of use past the limits (overage, extra usage), as
/// sent: shown only in the dump.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Overage {
    pub status: Option<String>,
    pub using: Option<bool>,
    pub reason: Option<String>,
}

/// The account's limits as the agent last sent them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// Every window read, in the order of the agent's map.
    pub windows: Vec<LimitWindow>,
    /// The window the agent names as nearest its limit, when it does.
    pub nearest_kind: Option<WindowName>,
    pub overage: Option<Overage>,
}

/// The limits Claude sent with its usage (decision 2): the conversation's
/// kept `usage_update` keys' `_meta["_claude/rateLimit"]`. `None` when
/// there is none, when it isn't an object, or when it holds neither a
/// window nor an overage field. Each window is read on its own, a field of
/// the wrong type left `None`; with no `unifiedWindows`, the top level
/// makes one window named by `rateLimitType`. Never panics.
pub fn claude_limits(usage: &serde_json::Map<String, serde_json::Value>) -> Option<Limits> {
    let limit = usage.get("_meta")?.as_object()?.get("_claude/rateLimit")?.as_object()?;
    let nearest_kind = text(limit, "rateLimitType").map(WindowName);
    let mut windows: Vec<LimitWindow> = limit
        .get("unifiedWindows")
        .and_then(serde_json::Value::as_object)
        .map(|unified| {
            unified
                .iter()
                .filter_map(|(name, window)| Some(window_of(WindowName(name.clone()), window.as_object()?)))
                .collect()
        })
        .unwrap_or_default();
    if windows.is_empty()
        && let Some(name) = &nearest_kind
    {
        windows.push(window_of(name.clone(), limit));
    }
    let overage = Overage {
        status: text(limit, "overageStatus"),
        using: limit.get("isUsingOverage").and_then(serde_json::Value::as_bool),
        reason: text(limit, "overageDisabledReason"),
    };
    let overage = (overage != Overage::default()).then_some(overage);
    if windows.is_empty() && overage.is_none() {
        return None;
    }
    Some(Limits { windows, nearest_kind, overage })
}

/// A window from an object with `utilization`, `resetsAt` and `status`.
fn window_of(name: WindowName, fields: &serde_json::Map<String, serde_json::Value>) -> LimitWindow {
    let used = fields.get("utilization").and_then(serde_json::Value::as_f64).and_then(Share::from_fraction);
    let resets_at = fields.get("resetsAt").and_then(epoch_seconds);
    let status = fields
        .get("status")
        .and_then(serde_json::Value::as_str)
        .map_or(WindowStatus::Allowed, WindowStatus::parse);
    LimitWindow { name, used, resets_at, status, minutes: None }
}

/// The limits Codex wrote in its rollout, as the server read them into the
/// conversation's `files` (OpenSpec change `agents-usage-codex`, decision
/// 8): `files["codex"]["rate_limits"]`'s `primary` then `secondary`, each
/// read on its own when it is an object. `None` when `rate_limits` isn't an
/// object or holds neither window. A window's share is `used_percent` / 100,
/// its reset `resets_at` when a whole number of seconds, its length
/// `window_minutes`; it is `Rejected` at 100% or more, else `Allowed`, as
/// Codex sends no status of its own. Never panics.
pub fn codex_limits(files: &serde_json::Map<String, serde_json::Value>) -> Option<Limits> {
    let limits = files.get("codex")?.as_object()?.get("rate_limits")?.as_object()?;
    let windows: Vec<LimitWindow> = ["primary", "secondary"]
        .into_iter()
        .filter_map(|name| {
            let fields = limits.get(name)?.as_object()?;
            let used = fields
                .get("used_percent")
                .and_then(serde_json::Value::as_f64)
                .and_then(|percent| Share::from_fraction(percent / 100.0));
            let status = if used.is_some_and(|used| used.percent() >= 100) { WindowStatus::Rejected } else { WindowStatus::Allowed };
            Some(LimitWindow {
                name: WindowName(name.into()),
                used,
                resets_at: fields.get("resets_at").and_then(whole_number).map(EpochSeconds),
                status,
                minutes: fields.get("window_minutes").and_then(whole_number),
            })
        })
        .collect();
    if windows.is_empty() {
        return None;
    }
    Some(Limits { windows, nearest_kind: None, overage: None })
}

/// A non-negative whole number: an integer, or a number with no fraction
/// (`300.0`); a fraction or anything else is `None`.
fn whole_number(value: &serde_json::Value) -> Option<u64> {
    if let Some(number) = value.as_u64() {
        return Some(number);
    }
    let number = value.as_f64().filter(|number| number.is_finite() && *number >= 0.0 && number.fract() == 0.0)?;
    // Past `u64::MAX` it isn't a moment or a length this reads.
    (number < u64::MAX as f64).then_some(number as u64)
}

/// A time in epoch seconds: a whole number, or a non-negative fraction
/// rounded down.
fn epoch_seconds(value: &serde_json::Value) -> Option<EpochSeconds> {
    if let Some(seconds) = value.as_u64() {
        return Some(EpochSeconds(seconds));
    }
    let seconds = value.as_f64().filter(|seconds| seconds.is_finite() && *seconds >= 0.0)?;
    Some(EpochSeconds(seconds as u64))
}

fn text(fields: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<String> {
    fields.get(key).and_then(serde_json::Value::as_str).map(str::to_string)
}

/// The window the row under the prompt input shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownLimit {
    /// Its place in [`Limits::windows`].
    pub index: usize,
    /// `Week 81% · resets 2d`, or `5h limit reached · resets 2h`.
    pub label: String,
    /// The label without its reset: `Week 81%`, `5h limit reached`, what
    /// the Context trigger reads with neither usage nor cost (G10 of
    /// `agents-ui-ai-elements`).
    pub brief: String,
    pub level: UsageLevel,
}

/// One limit window as a section of the Context card (G10 of
/// `agents-ui-ai-elements`): its name, its share for a bar, and what it
/// reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitSection {
    /// `5h`, `Week`, else the name as sent.
    pub name: String,
    /// The share used, rounded down.
    pub percent: u64,
    /// `81% · resets 2d`, or `limit reached · resets 2h`.
    pub label: String,
    pub level: UsageLevel,
}

/// What the limits show at a moment (decision 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitsView {
    /// The window nearest its limit, when one can show.
    pub shown: Option<ShownLimit>,
    /// Per window, in order: whether its reset has passed.
    pub expired: Vec<bool>,
    /// The earliest moment the view could change with no new update: the
    /// shown reset text's next step, or a candidate's reset.
    pub next_change: Option<EpochSeconds>,
}

const MINUTE: u64 = 60;
const HOUR: u64 = 3_600;
const DAY: u64 = 86_400;

/// What `limits` show at `now` (decision 3). A window can show with a share
/// and a reset after `now`; the one shown has the largest share, then is
/// the one the agent names as nearest, then resets first, then comes first.
pub fn limits_note(limits: &Limits, now: EpochSeconds) -> LimitsView {
    let expired = limits.windows.iter().map(|window| window.resets_at.is_some_and(|reset| reset <= now)).collect();
    let candidates: Vec<(usize, &LimitWindow, Share, EpochSeconds)> = limits
        .windows
        .iter()
        .enumerate()
        .filter_map(|(index, window)| {
            let reset = window.resets_at.filter(|reset| *reset > now)?;
            Some((index, window, window.used?, reset))
        })
        .collect();
    let named = |window: &LimitWindow| limits.nearest_kind.as_ref() == Some(&window.name);
    let nearest = candidates.iter().min_by(|a, b| {
        b.2.cmp(&a.2).then_with(|| named(b.1).cmp(&named(a.1))).then_with(|| a.3.cmp(&b.3)).then_with(|| a.0.cmp(&b.0))
    });
    let Some(&(index, window, used, reset)) = nearest else {
        return LimitsView { shown: None, expired, next_change: None };
    };
    let (count, unit, step) = time_left(reset.0 - now.0);
    let short = window.short();
    let (brief, label) = match window.status {
        WindowStatus::Rejected => (format!("{short} limit reached"), format!("{short} limit reached · resets {count}{unit}")),
        WindowStatus::Allowed | WindowStatus::Warning | WindowStatus::Other(_) => {
            (format!("{short} {}%", used.percent()), format!("{short} {}% · resets {count}{unit}", used.percent()))
        }
    };
    let level = window_level(window, used);
    // The text steps when the time left drops under `count` units; `1m`
    // holds until the reset itself.
    let step_at = if unit == "m" && count <= 1 { reset.0 } else { reset.0 - count * step + 1 };
    let others = candidates.iter().filter(|candidate| candidate.0 != index).map(|candidate| candidate.3.0);
    let next_change = others.chain([step_at, reset.0]).min().map(EpochSeconds);
    LimitsView { shown: Some(ShownLimit { index, label, brief, level }), expired, next_change }
}

/// `left` seconds as the reset reads them: whole minutes under an hour (at
/// least one), whole hours under a day, else whole days; with the unit's
/// length in seconds. The settings dialog's Usage section reads a reported
/// window's reset the same way.
pub fn time_left(left: u64) -> (u64, &'static str, u64) {
    if left < HOUR {
        ((left / MINUTE).max(1), "m", MINUTE)
    } else if left < DAY {
        (left / HOUR, "h", HOUR)
    } else {
        (left / DAY, "d", DAY)
    }
}

/// Whether a window warns: its status says so, or it is
/// [`HIGH_USAGE_PERCENT`] or more used.
fn window_level(window: &LimitWindow, used: Share) -> UsageLevel {
    let warns = match window.status {
        WindowStatus::Allowed => false,
        WindowStatus::Warning | WindowStatus::Rejected | WindowStatus::Other(_) => true,
    };
    if warns || used.percent() >= HIGH_USAGE_PERCENT { UsageLevel::High } else { UsageLevel::Normal }
}

/// The Context card's limit sections at `now` (G10 of
/// `agents-ui-ai-elements`): each window that could show in
/// [`limits_note`] (a share, and a reset after `now`), in the agent's
/// order.
pub fn limit_sections(limits: &Limits, now: EpochSeconds) -> Vec<LimitSection> {
    limits
        .windows
        .iter()
        .filter_map(|window| {
            let reset = window.resets_at.filter(|reset| *reset > now)?;
            let used = window.used?;
            let (count, unit, _) = time_left(reset.0 - now.0);
            let label = match window.status {
                WindowStatus::Rejected => format!("limit reached · resets {count}{unit}"),
                WindowStatus::Allowed | WindowStatus::Warning | WindowStatus::Other(_) => {
                    format!("{}% · resets {count}{unit}", used.percent())
                }
            };
            Some(LimitSection {
                name: window.short(),
                percent: used.percent(),
                label,
                level: window_level(window, used),
            })
        })
        .collect()
}

impl ChatModel {
    /// What the zone shows of the account's limits in the conversation it
    /// last saw, so a reattach, a respawn and a stopped agent keep them:
    /// from the first source the conversation holds (`quota::limits_of`,
    /// OpenSpec change `agents-quota-status`, decision 1), the quota's
    /// pools picked for the agent and its current model. The zone and the
    /// dump both read them here, so the two can't disagree. None while the
    /// agent hasn't sent any.
    pub fn zone_limits(&self) -> Option<ZoneLimits> {
        let from = limits_of(&self.session.conversation()?.details)?;
        Some(zone_windows(&from, self.session.agent_name().unwrap_or_default(), self.current_model()))
    }

    /// The current value of the agent's model option, when it has one.
    pub(super) fn current_model(&self) -> Option<&str> {
        self.options().iter().filter(|option| option.category == OptionCategory::Model).find_map(|option| match &option.kind {
            OptionControl::Select { current, .. } => Some(current.as_str()),
            OptionControl::Toggle { .. } => None,
        })
    }

    /// What the limits show at `now`, beside [`Self::usage_note`]; a quota
    /// read long ago says so after the shown window's reset.
    pub fn limits_note(&self, now: EpochSeconds) -> Option<LimitsView> {
        let zone = self.zone_limits()?;
        let mut view = limits_note(&zone.limits, now);
        if let (Some(shown), Some(note)) = (view.shown.as_mut(), stale_note(zone.observed_at, now)) {
            shown.label.push_str(&note);
        }
        Some(view)
    }
}

#[cfg(test)]
mod tests {
    use super::super::quota::LimitsFrom;
    use super::*;
    use crate::agent::transcript::SessionDetails;

    fn usage(rate_limit: &str) -> serde_json::Map<String, serde_json::Value> {
        let text = format!(r#"{{"_meta":{{"_claude/rateLimit":{rate_limit}}}}}"#);
        match serde_json::from_str(&text) {
            Ok(serde_json::Value::Object(map)) => map,
            other => panic!("{text}: {other:?}"),
        }
    }

    fn limits(rate_limit: &str) -> Limits {
        claude_limits(&usage(rate_limit)).expect("limits")
    }

    fn window(name: &str, used: Option<f64>, resets: Option<u64>, status: WindowStatus) -> LimitWindow {
        LimitWindow {
            name: WindowName(name.into()),
            used: used.and_then(Share::from_fraction),
            resets_at: resets.map(EpochSeconds),
            status,
            minutes: None,
        }
    }

    fn claude_overage() -> Option<Overage> {
        Some(Overage {
            status: Some("rejected".into()),
            using: Some(false),
            reason: Some("org_level_disabled".into()),
        })
    }

    /// The fixtures' first shape (claude-agent-acp 0.112–0.113): a warning
    /// at the top while every window is allowed.
    #[test]
    fn a_warning_at_the_top_with_allowed_windows() {
        let read = limits(
            r#"{"status":"allowed_warning","resetsAt":1796356800,"rateLimitType":"seven_day","utilization":0.59,"overageStatus":"rejected","overageDisabledReason":"org_level_disabled","isUsingOverage":false,"unifiedWindows":{"five_hour":{"utilization":0.53,"resetsAt":1795894200,"status":"allowed"},"seven_day":{"utilization":0.59,"resetsAt":1796356800,"status":"allowed"}}}"#,
        );
        assert_eq!(
            read,
            Limits {
                windows: vec![
                    window("five_hour", Some(0.53), Some(1_795_894_200), WindowStatus::Allowed),
                    window("seven_day", Some(0.59), Some(1_796_356_800), WindowStatus::Allowed),
                ],
                nearest_kind: Some(WindowName("seven_day".into())),
                overage: claude_overage(),
            }
        );
    }

    /// The second shape: a warning window carrying `surpassedThreshold`.
    #[test]
    fn a_warning_window_with_its_threshold() {
        let read = limits(
            r#"{"status":"allowed_warning","resetsAt":1796356800,"rateLimitType":"seven_day","utilization":0.81,"overageStatus":"rejected","overageDisabledReason":"org_level_disabled","isUsingOverage":false,"surpassedThreshold":0.75,"unifiedWindows":{"five_hour":{"utilization":0.15,"resetsAt":1795986000,"status":"allowed"},"seven_day":{"utilization":0.81,"resetsAt":1796356800,"status":"allowed_warning","surpassedThreshold":0.75}}}"#,
        );
        assert_eq!(read.windows[1], window("seven_day", Some(0.81), Some(1_796_356_800), WindowStatus::Warning));
        assert_eq!(read.windows[1].used.map(Share::percent), Some(81), "0.81 is 81%, not 80%");
        assert_eq!(read.windows[0].status, WindowStatus::Allowed);
    }

    /// The third shape: no `utilization` at the top.
    #[test]
    fn no_share_at_the_top() {
        let read = limits(
            r#"{"status":"allowed","resetsAt":1795742400,"rateLimitType":"five_hour","overageStatus":"rejected","overageDisabledReason":"org_level_disabled","isUsingOverage":false,"unifiedWindows":{"five_hour":{"utilization":0.02,"resetsAt":1795742400,"status":"allowed"},"seven_day":{"utilization":0.69,"resetsAt":1795752000,"status":"allowed"}}}"#,
        );
        assert_eq!(read.nearest_kind, Some(WindowName("five_hour".into())));
        assert_eq!(read.windows.len(), 2);
        assert_eq!(read.windows[0].used.map(Share::percent), Some(2));
    }

    #[test]
    fn what_isnt_an_object_reads_as_no_limits() {
        assert_eq!(claude_limits(&usage(r#""busy""#)), None);
        assert_eq!(claude_limits(&usage("[]")), None);
        assert_eq!(claude_limits(&usage("{}")), None, "neither a window nor an overage");
        assert_eq!(claude_limits(&serde_json::Map::new()), None);
        let other: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(r#"{"_meta":"x"}"#).expect("json");
        assert_eq!(claude_limits(&other), None);
    }

    #[test]
    fn a_bad_field_leaves_its_window_without_it() {
        let read = limits(
            r#"{"unifiedWindows":{"five_hour":{"utilization":"high","resetsAt":"soon","status":3},"seven_day":{"utilization":0.4,"resetsAt":1796356800.7,"status":"allowed"},"odd":"x"}}"#,
        );
        assert_eq!(
            read.windows,
            vec![
                window("five_hour", None, None, WindowStatus::Allowed),
                window("seven_day", Some(0.4), Some(1_796_356_800), WindowStatus::Allowed),
            ],
            "a window that isn't an object is left out"
        );
        assert_eq!(read.overage, None);
        assert_eq!(read.nearest_kind, None);
    }

    #[test]
    fn with_no_windows_the_top_level_is_one() {
        let read = limits(r#"{"status":"allowed","rateLimitType":"five_hour","utilization":0.3,"resetsAt":1000}"#);
        assert_eq!(read.windows, vec![window("five_hour", Some(0.3), Some(1_000), WindowStatus::Allowed)]);
        let read = limits(r#"{"status":"allowed","rateLimitType":"five_hour","resetsAt":1000}"#);
        assert_eq!(read.windows, vec![window("five_hour", None, Some(1_000), WindowStatus::Allowed)]);
        assert_eq!(claude_limits(&usage(r#"{"utilization":0.3,"resetsAt":1000}"#)), None, "no name, no window");
    }

    #[test]
    fn unknown_statuses_are_kept_and_shares_past_the_limit_too() {
        let read = limits(
            r#"{"unifiedWindows":{"five_hour":{"utilization":1.25,"resetsAt":1000,"status":"throttled"},"seven_day":{"utilization":-0.5,"resetsAt":1000,"status":"rejected"}}}"#,
        );
        assert_eq!(read.windows[0].status, WindowStatus::Other("throttled".into()));
        assert_eq!(read.windows[0].status.word(), "other:throttled");
        assert_eq!(read.windows[0].used.map(Share::percent), Some(125));
        assert_eq!(read.windows[1].used.map(Share::percent), Some(0), "a negative share is none used");
        assert_eq!(read.windows[1].status.word(), "rejected");
        assert_eq!(WindowStatus::Warning.word(), "warning");
        assert_eq!(WindowStatus::Allowed.word(), "allowed");
        assert_eq!(Share::from_fraction(f64::NAN), None);
        assert_eq!(Share::from_fraction(1e300), Some(Share(u64::MAX)));
    }

    /// Claude's windows, with no length, read by their names as before.
    #[test]
    fn short_names() {
        let short = |name: &str| window(name, None, None, WindowStatus::Allowed).short();
        assert_eq!(short("five_hour"), "5h");
        assert_eq!(short("seven_day"), "Week");
        assert_eq!(short("seven_day_opus"), "seven_day_opus");
    }

    /// The spec's "A limit window is named by its length": minutes first,
    /// then the name.
    #[test]
    fn a_window_with_a_length_is_named_by_it() {
        let short = |name: &str, minutes: u64| LimitWindow { minutes: Some(minutes), ..window(name, None, None, WindowStatus::Allowed) }.short();
        for (minutes, text) in [
            (300, "5h"),
            (10_080, "Week"),
            (60, "1h"),
            (1_380, "23h"),
            (1_440, "1d"),
            (2_880, "2d"),
            (43_200, "30d"),
            (20_160, "14d"),
            (90, "primary"),
            (1, "primary"),
            (1_500, "primary"),
            (0, "primary"),
        ] {
            assert_eq!(short("primary", minutes), text, "{minutes} minutes");
        }
        assert_eq!(short("five_hour", 10_080), "Week", "the length wins over the name");
        assert_eq!(short("five_hour", 90), "5h", "an odd length falls back to the name's short form");
    }

    /// Codex's entry in the conversation's `files`, `rate_limits` as given.
    fn codex(rate_limits: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
        let serde_json::Value::Object(files) =
            serde_json::json!({"codex": {"rate_limits": rate_limits, "timestamp": "2026-12-11T14:23:05.123Z"}})
        else {
            unreachable!()
        };
        files
    }

    fn codex_window(percent: f64, minutes: u64, resets: u64) -> serde_json::Value {
        serde_json::json!({"used_percent": percent, "window_minutes": minutes, "resets_at": resets})
    }

    fn sections(limits: &Limits, now: EpochSeconds) -> Vec<(String, String, UsageLevel)> {
        limit_sections(limits, now).into_iter().map(|section| (section.name, section.label, section.level)).collect()
    }

    /// The spec's "Shown": both windows, each named by its length, the
    /// weekly one nearest its limit and warning.
    #[test]
    fn codexs_two_windows_show() {
        let files = codex(serde_json::json!({
            "limit_id": "codex",
            "primary": codex_window(42.0, 300, NOW.0 + 3 * HOUR + 20 * MINUTE),
            "secondary": codex_window(81.0, 10_080, NOW.0 + DAYS_2_HOURS_5),
            "plan_type": "plus"
        }));
        let read = codex_limits(&files).expect("limits");
        assert_eq!(
            read,
            Limits {
                windows: vec![
                    LimitWindow { minutes: Some(300), ..window("primary", Some(0.42), at(3 * HOUR + 20 * MINUTE), WindowStatus::Allowed) },
                    LimitWindow { minutes: Some(10_080), ..window("secondary", Some(0.81), at(DAYS_2_HOURS_5), WindowStatus::Allowed) },
                ],
                nearest_kind: None,
                overage: None,
            }
        );
        assert_eq!(shown(&read, NOW), Some((1, "Week 81% · resets 2d".into(), UsageLevel::High)));
        assert_eq!(
            sections(&read, NOW),
            vec![
                ("5h".into(), "42% · resets 3h".into(), UsageLevel::Normal),
                ("Week".into(), "81% · resets 2d".into(), UsageLevel::High),
            ]
        );
    }

    /// The spec's "Reached", and a share past 100%.
    #[test]
    fn codex_at_or_past_its_limit_reads_reached() {
        for percent in [100.0, 120.0] {
            let files = codex(serde_json::json!({"primary": codex_window(percent, 300, NOW.0 + 50 * MINUTE), "secondary": null}));
            let read = codex_limits(&files).expect("limits");
            assert_eq!(read.windows[0].status, WindowStatus::Rejected, "{percent}");
            assert_eq!(shown(&read, NOW), Some((0, "5h limit reached · resets 50m".into(), UsageLevel::High)), "{percent}");
            assert_eq!(sections(&read, NOW), vec![("5h".into(), "limit reached · resets 50m".into(), UsageLevel::High)]);
        }
        let files = codex(serde_json::json!({"primary": codex_window(99.9, 300, NOW.0 + 50 * MINUTE)}));
        assert_eq!(codex_limits(&files).expect("limits").windows[0].status, WindowStatus::Allowed, "99.9% is short of it");
    }

    /// The spec's "Only one window".
    #[test]
    fn codex_with_one_window_shows_it_alone() {
        let files = codex(serde_json::json!({"primary": codex_window(20.0, 300, NOW.0 + 4 * HOUR), "secondary": null}));
        let read = codex_limits(&files).expect("limits");
        assert_eq!(read.windows.len(), 1);
        assert_eq!(sections(&read, NOW), vec![("5h".into(), "20% · resets 4h".into(), UsageLevel::Normal)]);
        assert_eq!(shown(&read, NOW).map(|shown| shown.1).as_deref(), Some("5h 20% · resets 4h"));
    }

    /// The spec's "Unreadable", both windows `null`, and no entry at all.
    #[test]
    fn unreadable_codex_limits_are_none() {
        assert_eq!(codex_limits(&codex(serde_json::json!("busy"))), None);
        assert_eq!(codex_limits(&codex(serde_json::json!(null))), None);
        assert_eq!(codex_limits(&codex(serde_json::json!([]))), None);
        assert_eq!(codex_limits(&codex(serde_json::json!({"primary": null, "secondary": null}))), None, "both windows null");
        assert_eq!(codex_limits(&codex(serde_json::json!({"primary": "x", "secondary": 3}))), None);
        assert_eq!(codex_limits(&serde_json::Map::new()), None);
        let serde_json::Value::Object(odd) = serde_json::json!({"codex": "x"}) else { unreachable!() };
        assert_eq!(codex_limits(&odd), None);
        let serde_json::Value::Object(other) = serde_json::json!({"copilot": {"rate_limits": {"primary": {"used_percent": 1}}}}) else {
            unreachable!()
        };
        assert_eq!(codex_limits(&other), None, "another source's entry");
    }

    /// The spec's "Other lengths" and "An odd length".
    #[test]
    fn codexs_windows_read_by_their_length() {
        let files = codex(serde_json::json!({
            "primary": codex_window(10.0, 60, NOW.0 + 30 * MINUTE),
            "secondary": codex_window(5.0, 43_200, NOW.0 + 20 * DAY)
        }));
        let names: Vec<String> = sections(&codex_limits(&files).expect("limits"), NOW).into_iter().map(|section| section.0).collect();
        assert_eq!(names, vec!["1h", "30d"]);
        let files = codex(serde_json::json!({"primary": codex_window(10.0, 90, NOW.0 + 30 * MINUTE)}));
        assert_eq!(shown(&codex_limits(&files).expect("limits"), NOW).map(|shown| shown.1).as_deref(), Some("primary 10% · resets 30m"));
    }

    /// Each field on its own: a wrong type leaves it `None`, a fractional
    /// or string reset is unread, a float length with no fraction is read.
    #[test]
    fn a_bad_codex_field_leaves_its_window_without_it() {
        let files = codex(serde_json::json!({
            "primary": {"used_percent": "high", "window_minutes": "300", "resets_at": "soon"},
            "secondary": {"used_percent": 40, "window_minutes": 10_080.0, "resets_at": 1_800_000_000.5}
        }));
        let read = codex_limits(&files).expect("limits");
        assert_eq!(
            read.windows,
            vec![
                window("primary", None, None, WindowStatus::Allowed),
                LimitWindow { minutes: Some(10_080), ..window("secondary", Some(0.4), None, WindowStatus::Allowed) },
            ]
        );
        assert_eq!(limits_note(&read, NOW).shown, None, "no window with both a share and a reset");
        let files = codex(serde_json::json!({"primary": {"used_percent": 7.5, "resets_at": 1_800_003_600.0, "window_minutes": -5}}));
        let read = codex_limits(&files).expect("limits");
        assert_eq!(read.windows[0].resets_at, Some(EpochSeconds(1_800_003_600)), "a whole float");
        assert_eq!(read.windows[0].minutes, None, "a negative length");
        assert_eq!(read.windows[0].used.map(Share::percent), Some(7), "rounded down");
        assert_eq!(read.windows[0].short(), "primary");
    }

    /// The value captured from codex-cli 0.172.0 on the ChatGPT free plan:
    /// one 30-day window, a float share, the rest unread here.
    #[test]
    fn codexs_captured_free_plan_limits() {
        let rate_limits: serde_json::Value = serde_json::from_str(
            r#"{"limit_id":"codex","limit_name":null,"primary":{"used_percent":9.0,"window_minutes":43200,"resets_at":1798167105},"secondary":null,"credits":{"has_credits":false,"unlimited":false,"balance":null},"individual_limit":null,"spend_control_reached":null,"plan_type":"free","rate_limit_reached_type":null}"#,
        )
        .expect("json");
        let read = codex_limits(&codex(rate_limits)).expect("limits");
        assert_eq!(
            read,
            Limits {
                windows: vec![LimitWindow { minutes: Some(43_200), ..window("primary", Some(0.09), Some(1_798_167_105), WindowStatus::Allowed) }],
                nearest_kind: None,
                overage: None,
            }
        );
        let now = EpochSeconds(1_796_000_000);
        assert_eq!(shown(&read, now), Some((0, "30d 9% · resets 25d".into(), UsageLevel::Normal)));
        assert_eq!(limits_note(&read, now).shown.map(|shown| shown.brief).as_deref(), Some("30d 9%"));
    }

    fn details(usage: serde_json::Value, files: serde_json::Map<String, serde_json::Value>) -> SessionDetails {
        let serde_json::Value::Object(usage) = usage else { unreachable!() };
        SessionDetails { usage, files, ..SessionDetails::default() }
    }

    /// With no quota (`agents-quota-status`, decision 1): Claude's when its
    /// usage holds them (as before, and over Codex's when both are
    /// present), else Codex's; neither, none.
    #[test]
    fn the_conversations_limits_are_claudes_else_codexs() {
        let conversation_limits = |details: &SessionDetails| {
            limits_of(details).map(|from| match from {
                LimitsFrom::Claude(limits) | LimitsFrom::Codex(limits) => limits,
                LimitsFrom::Quota(quota) => panic!("no quota here: {quota:?}"),
            })
        };
        let claude = serde_json::json!({"_meta": {"_claude/rateLimit": {"rateLimitType": "five_hour", "utilization": 0.3, "resetsAt": NOW.0 + HOUR}}});
        let files = codex(serde_json::json!({"primary": codex_window(42.0, 300, NOW.0 + HOUR)}));
        let claudes = claude_limits(&usage(&format!(r#"{{"rateLimitType":"five_hour","utilization":0.3,"resetsAt":{}}}"#, NOW.0 + HOUR)));
        assert_eq!(conversation_limits(&details(claude.clone(), serde_json::Map::new())), claudes, "Claude's as before");
        assert_eq!(conversation_limits(&details(claude, files.clone())), claudes, "Claude's preferred");
        assert_eq!(conversation_limits(&details(serde_json::json!({}), files.clone())), codex_limits(&files));
        assert!(codex_limits(&files).is_some());
        assert_eq!(conversation_limits(&SessionDetails::default()), None);
        let unreadable = serde_json::json!({"_meta": {"_claude/rateLimit": "busy"}});
        assert_eq!(conversation_limits(&details(unreadable, files.clone())), codex_limits(&files), "unreadable Claude limits fall through");
    }

    const NOW: EpochSeconds = EpochSeconds(1_800_000_000);

    fn at(seconds: u64) -> Option<u64> {
        Some(NOW.0 + seconds)
    }

    fn two(five: (f64, u64, WindowStatus), week: (f64, u64, WindowStatus), nearest: Option<&str>) -> Limits {
        Limits {
            windows: vec![
                window("five_hour", Some(five.0), at(five.1), five.2),
                window("seven_day", Some(week.0), at(week.1), week.2),
            ],
            nearest_kind: nearest.map(|name| WindowName(name.into())),
            overage: None,
        }
    }

    fn shown(limits: &Limits, now: EpochSeconds) -> Option<(usize, String, UsageLevel)> {
        limits_note(limits, now).shown.map(|shown| (shown.index, shown.label, shown.level))
    }

    const DAYS_2_HOURS_5: u64 = 2 * DAY + 5 * HOUR;

    /// The spec's "Shown" and "The nearer window changes".
    #[test]
    fn the_largest_share_shows() {
        let read = two((0.17, 3 * HOUR + 20 * MINUTE, WindowStatus::Allowed), (0.81, DAYS_2_HOURS_5, WindowStatus::Warning), None);
        assert_eq!(shown(&read, NOW), Some((1, "Week 81% · resets 2d".into(), UsageLevel::High)));
        let read = two((0.92, 40 * MINUTE, WindowStatus::Allowed), (0.85, DAYS_2_HOURS_5, WindowStatus::Allowed), None);
        assert_eq!(shown(&read, NOW), Some((0, "5h 92% · resets 40m".into(), UsageLevel::High)));
    }

    /// The spec's "A tie": the named window, then the earlier reset, then
    /// the first.
    #[test]
    fn ties_go_to_the_named_window_then_the_earlier_reset_then_the_first() {
        let read = two((0.5, HOUR, WindowStatus::Allowed), (0.5, 3 * DAY, WindowStatus::Allowed), Some("seven_day"));
        assert_eq!(shown(&read, NOW).map(|shown| shown.0), Some(1));
        let read = two((0.5, 3 * DAY, WindowStatus::Allowed), (0.5, HOUR, WindowStatus::Allowed), None);
        assert_eq!(shown(&read, NOW).map(|shown| shown.0), Some(1), "the earlier reset");
        let read = two((0.5, 3 * DAY, WindowStatus::Allowed), (0.5, HOUR, WindowStatus::Allowed), Some("other"));
        assert_eq!(shown(&read, NOW).map(|shown| shown.0), Some(1), "a name no window has is no tie-break");
        let read = two((0.5, HOUR, WindowStatus::Allowed), (0.5, HOUR, WindowStatus::Allowed), None);
        assert_eq!(shown(&read, NOW).map(|shown| shown.0), Some(0), "the first");
    }

    /// The spec's "Only the top level" and "A window without a share".
    #[test]
    fn only_a_window_with_a_share_and_a_reset_shows() {
        let top = limits(&format!(r#"{{"rateLimitType":"five_hour","utilization":0.3,"resetsAt":{}}}"#, NOW.0 + 2 * HOUR));
        assert_eq!(shown(&top, NOW), Some((0, "5h 30% · resets 2h".into(), UsageLevel::Normal)));
        let bare = limits(&format!(r#"{{"rateLimitType":"five_hour","resetsAt":{}}}"#, NOW.0 + 2 * HOUR));
        assert_eq!(limits_note(&bare, NOW), LimitsView { shown: None, expired: vec![false], next_change: None });
        let no_reset = Limits { windows: vec![window("five_hour", Some(0.3), None, WindowStatus::Allowed)], nearest_kind: None, overage: None };
        assert_eq!(limits_note(&no_reset, NOW), LimitsView { shown: None, expired: vec![false], next_change: None });
    }

    /// The spec's "One bad window".
    #[test]
    fn a_bad_window_is_passed_over() {
        let read = limits(&format!(
            r#"{{"unifiedWindows":{{"five_hour":{{"utilization":"high","resetsAt":{}}},"seven_day":{{"utilization":0.4,"resetsAt":{}}}}}}}"#,
            NOW.0 + HOUR,
            NOW.0 + 3 * DAY
        ));
        assert_eq!(shown(&read, NOW), Some((1, "Week 40% · resets 3d".into(), UsageLevel::Normal)));
    }

    /// The spec's "Units", and the boundaries either side.
    #[test]
    fn the_reset_reads_in_whole_units_rounded_down() {
        let label = |left: u64| {
            let read = Limits { windows: vec![window("five_hour", Some(0.4), at(left), WindowStatus::Allowed)], nearest_kind: None, overage: None };
            shown(&read, NOW).map(|shown| shown.1)
        };
        for (left, text) in [
            (59 * MINUTE + 30, "5h 40% · resets 59m"),
            (23 * HOUR + 59 * MINUTE, "5h 40% · resets 23h"),
            (DAY + 23 * HOUR, "5h 40% · resets 1d"),
            (20, "5h 40% · resets 1m"),
            (1, "5h 40% · resets 1m"),
            (119, "5h 40% · resets 1m"),
            (120, "5h 40% · resets 2m"),
            (HOUR - 1, "5h 40% · resets 59m"),
            (HOUR, "5h 40% · resets 1h"),
            (DAY - 1, "5h 40% · resets 23h"),
            (DAY, "5h 40% · resets 1d"),
            (2 * HOUR, "5h 40% · resets 2h"),
            (HOUR + 59 * MINUTE, "5h 40% · resets 1h"),
        ] {
            assert_eq!(label(left).as_deref(), Some(text), "{left}s left");
        }
    }

    /// The spec's "Reached".
    #[test]
    fn a_rejected_window_says_its_limit_is_reached() {
        let read = Limits {
            windows: vec![window("five_hour", Some(1.0), at(2 * HOUR + 10 * MINUTE), WindowStatus::Rejected)],
            nearest_kind: None,
            overage: None,
        };
        assert_eq!(shown(&read, NOW), Some((0, "5h limit reached · resets 2h".into(), UsageLevel::High)));
    }

    /// G10 of `agents-ui-ai-elements`: the Context card's sections, one
    /// per window that could show, in order; the trigger's brief text.
    #[test]
    fn each_window_that_could_show_is_a_section() {
        let mut read = two((0.17, 3 * HOUR + 20 * MINUTE, WindowStatus::Allowed), (0.81, DAYS_2_HOURS_5, WindowStatus::Warning), None);
        read.windows.push(window("opus", None, at(DAY), WindowStatus::Allowed));
        read.windows.push(window("gone", Some(0.5), Some(NOW.0), WindowStatus::Allowed));
        let sections = limit_sections(&read, NOW);
        assert_eq!(
            sections,
            vec![
                LimitSection { name: "5h".into(), percent: 17, label: "17% · resets 3h".into(), level: UsageLevel::Normal },
                LimitSection { name: "Week".into(), percent: 81, label: "81% · resets 2d".into(), level: UsageLevel::High },
            ],
            "no share or a passed reset: no section"
        );
        assert_eq!(limits_note(&read, NOW).shown.map(|shown| shown.brief).as_deref(), Some("Week 81%"));
        let reached = Limits {
            windows: vec![window("five_hour", Some(1.0), at(2 * HOUR + 10 * MINUTE), WindowStatus::Rejected)],
            nearest_kind: None,
            overage: None,
        };
        assert_eq!(limit_sections(&reached, NOW)[0].label, "limit reached · resets 2h");
        assert_eq!(limits_note(&reached, NOW).shown.map(|shown| shown.brief).as_deref(), Some("5h limit reached"));
    }

    /// The spec's "Claude warns" and "Nearly used", and an unknown status.
    #[test]
    fn levels() {
        let level = |used: f64, status: WindowStatus| {
            let read = Limits { windows: vec![window("seven_day", Some(used), at(DAY), status)], nearest_kind: None, overage: None };
            shown(&read, NOW).map(|shown| shown.2)
        };
        assert_eq!(level(0.77, WindowStatus::Warning), Some(UsageLevel::High), "Claude warns");
        assert_eq!(level(0.8, WindowStatus::Allowed), Some(UsageLevel::High), "80%");
        assert_eq!(level(0.79, WindowStatus::Allowed), Some(UsageLevel::Normal), "79%");
        assert_eq!(level(0.1, WindowStatus::Other("throttled".into())), Some(UsageLevel::High), "an unknown status warns");
        assert_eq!(level(0.1, WindowStatus::Rejected), Some(UsageLevel::High));
    }

    /// The spec's "The nearer window reset", and every window expired.
    #[test]
    fn a_window_past_its_reset_gives_way() {
        let read = two((0.92, MINUTE, WindowStatus::Allowed), (0.85, DAYS_2_HOURS_5, WindowStatus::Allowed), None);
        assert_eq!(shown(&read, NOW).map(|shown| shown.1).as_deref(), Some("5h 92% · resets 1m"));
        let later = EpochSeconds(NOW.0 + MINUTE);
        let view = limits_note(&read, later);
        assert_eq!(view.shown.map(|shown| shown.label).as_deref(), Some("Week 85% · resets 2d"));
        assert_eq!(view.expired, vec![true, false], "expired at its reset");
        let gone = EpochSeconds(NOW.0 + DAYS_2_HOURS_5);
        assert_eq!(limits_note(&read, gone), LimitsView { shown: None, expired: vec![true, true], next_change: None });
    }

    /// The spec's "Time passes", and the next change for each unit.
    #[test]
    fn the_next_change_is_the_texts_next_step_or_a_reset() {
        let one = |left: u64| Limits { windows: vec![window("five_hour", Some(0.4), at(left), WindowStatus::Allowed)], nearest_kind: None, overage: None };
        let next = |left: u64| limits_note(&one(left), NOW).next_change.map(|at| at.0 - NOW.0);
        // `2h` holds while 7,200 s or more are left: from 2h 30m, 30m 1s on.
        assert_eq!(next(2 * HOUR + 30 * MINUTE), Some(30 * MINUTE + 1));
        assert_eq!(next(2 * HOUR), Some(1), "at exactly 2h, a second later");
        let read = one(2 * HOUR);
        assert_eq!(shown(&read, EpochSeconds(NOW.0 + 2 * MINUTE)).map(|shown| shown.1).as_deref(), Some("5h 40% · resets 1h"));
        assert_eq!(shown(&read, EpochSeconds(NOW.0 + HOUR)).map(|shown| shown.1).as_deref(), Some("5h 40% · resets 1h"));
        assert_eq!(shown(&read, EpochSeconds(NOW.0 + HOUR + 1)).map(|shown| shown.1).as_deref(), Some("5h 40% · resets 59m"));
        assert_eq!(next(5 * MINUTE + 30), Some(31), "minutes: at 4m 59s left");
        assert_eq!(next(90), Some(90), "1m holds to the reset");
        assert_eq!(next(2 * DAY + 5 * HOUR), Some(5 * HOUR + 1), "days");
        assert_eq!(next(HOUR), Some(1), "1h becomes 59m a second later");
        // Another candidate's earlier reset comes first.
        let read = two((0.1, 30, WindowStatus::Allowed), (0.85, DAYS_2_HOURS_5, WindowStatus::Allowed), None);
        assert_eq!(limits_note(&read, NOW).next_change, Some(EpochSeconds(NOW.0 + 30)));
    }

    #[test]
    fn epoch_seconds_from_json() {
        assert_eq!(epoch_seconds(&serde_json::json!(12)), Some(EpochSeconds(12)));
        assert_eq!(epoch_seconds(&serde_json::json!(12.9)), Some(EpochSeconds(12)));
        assert_eq!(epoch_seconds(&serde_json::json!(-1)), None);
        assert_eq!(epoch_seconds(&serde_json::json!("12")), None);
    }
}
