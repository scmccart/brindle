//! The agent's quota as the zone shows it (OpenSpec change
//! `agents-quota-status`, decisions 1, 5 and 9): which source a
//! conversation's limits come from, which of the quota's pools and meters
//! show, what they are named, how old a read is, and the words of a turn
//! refused at a limit.
//!
//! Pure: the conversation's details, the agent's name, its current model
//! and `now` in, values out (`fcis R1`, `R2`).

use super::limits::{EpochSeconds, LimitSection, LimitWindow, Limits, Share, WindowName, WindowStatus, claude_limits, codex_limits, time_left};
use super::usage::{HIGH_USAGE_PERCENT, UsageLevel};
use crate::agent::transcript::{
    LimitHit, MeterStatus, Nano, PoolState, QuotaAmounts, QuotaMeter, QuotaPool, QuotaSnapshot, QuotaSource, QuotaUnit,
    SessionDetails, TurnState, WindowLength,
};

/// How old a quota read may be before its windows say when it was read,
/// in seconds.
pub const STALE_AFTER: u64 = 6 * 3_600;

const MINUTES_PER_HOUR: u64 = 60;
const MINUTES_PER_DAY: u64 = 24 * MINUTES_PER_HOUR;
const MINUTES_PER_WEEK: u64 = 7 * MINUTES_PER_DAY;

/// What a pool of the agent's quota counts, in the agent's naming
/// ([`scope_of`]). The readers' changes add theirs (`types R12`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PoolScope {
    /// The plan's own windows.
    Plan,
    /// A window for one model, named by a part of its id (`fable`).
    Model(String),
    /// Use past the plan, paid by amount.
    Extra,
    /// A group of models sharing their windows, named by its label
    /// (`Gemini Models`): every pool Antigravity's CLI read (OpenSpec
    /// change `agents-usage-antigravity`, decision 6).
    Group(String),
    /// A pool the agent's table doesn't name: shown as `Plan` is.
    Other,
}

/// What `pool` of `quota` counts: a group's, for a read by Antigravity's
/// CLI, else by the agent's table ([`scope_of`]).
fn scope_in(quota: &QuotaSnapshot, agent: &str, pool: &QuotaPool) -> PoolScope {
    match quota.source {
        QuotaSource::AgyCli => PoolScope::Group(pool.label.clone().unwrap_or_else(|| pool.id.clone())),
        QuotaSource::Acp | QuotaSource::Other(_) => scope_of(agent, pool),
    }
}

/// The words a group's label names its models by: its words in lower
/// case, `models` and `and` dropped (`Claude and GPT models`: `claude`,
/// `gpt`).
fn group_words(label: &str) -> Vec<String> {
    label
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|word| !word.is_empty() && word != "models" && word != "and")
        .collect()
}

/// Whether model `model` (the conversation's current model value) is one
/// of group `label`'s: it holds one of the group's words.
pub fn in_group(label: &str, model: &str) -> bool {
    let model = model.to_lowercase();
    group_words(label).iter().any(|word| model.contains(word.as_str()))
}

/// The agents whose pools have a table.
enum Named {
    Claude,
    Codex,
}

/// The agent an `initialize` name is, when it has a table.
fn named(agent: &str) -> Option<Named> {
    if agent.ends_with("claude-agent-acp") {
        Some(Named::Claude)
    } else if agent.ends_with("codex-acp") {
        Some(Named::Codex)
    } else {
        None
    }
}

/// What `pool` counts for the agent named `agent` (its `initialize`
/// name): Claude's `plan` is the plan, `extra_usage` extra usage and
/// `seven_day_<m>` model `m`'s; Codex's `codex` the plan and `credits`
/// extra; any other pool, and every pool of another agent, `Other`.
pub fn scope_of(agent: &str, pool: &QuotaPool) -> PoolScope {
    match (named(agent), pool.id.as_str()) {
        (Some(Named::Claude), "plan") | (Some(Named::Codex), "codex") => PoolScope::Plan,
        (Some(Named::Claude), "extra_usage") | (Some(Named::Codex), "credits") => PoolScope::Extra,
        (Some(Named::Claude), id) => match id.strip_prefix("seven_day_") {
            Some(model) if !model.is_empty() => PoolScope::Model(model.to_owned()),
            Some(_) | None => PoolScope::Other,
        },
        (Some(Named::Codex) | None, _) => PoolScope::Other,
    }
}

/// Where a conversation's limits come from (decision 1): the first of the
/// agent's quota, Claude's `_claude/rateLimit` and Codex's rollout, used
/// whole, never merged. The quota is borrowed from the conversation, as
/// the zone reads it on every render (`process R14`).
#[derive(Debug, Clone, PartialEq)]
pub enum LimitsFrom<'a> {
    Quota(&'a QuotaSnapshot),
    Claude(Limits),
    Codex(Limits),
}

impl LimitsFrom<'_> {
    /// The dump's word for the source: `quota`, `claude` or `codex`.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Quota(_) => "quota",
            Self::Claude(_) => "claude",
            Self::Codex(_) => "codex",
        }
    }
}

/// The conversation's limits, from the first source it holds.
pub fn limits_of(details: &SessionDetails) -> Option<LimitsFrom<'_>> {
    if let Some(quota) = &details.quota {
        return Some(LimitsFrom::Quota(quota));
    }
    claude_limits(&details.usage)
        .map(LimitsFrom::Claude)
        .or_else(|| codex_limits(&details.files).map(LimitsFrom::Codex))
}

/// What the zone shows of a conversation's limits: the windows that can
/// show (as [`Limits`], which the row and the card read), extra usage's
/// sections, and when a quota was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneLimits {
    pub limits: Limits,
    /// `Extra $12.40 / $50.00`, after the windows.
    pub extras: Vec<LimitSection>,
    /// When the quota was read; none for the other sources.
    pub observed_at: Option<EpochSeconds>,
}

/// The windows the zone shows (spec "Which of the agent's quota windows
/// show"): for the quota, every `Plan` and `Other` pool's meters, a
/// `Model(m)` pool's only while `model` (the conversation's current model
/// value) holds `m` (case-insensitive) or one of its meters is marked, an
/// `Extra` pool's amounts while it is available, and nothing of a pool
/// without meters; the other sources as they are.
pub fn zone_windows(from: &LimitsFrom, agent: &str, model: Option<&str>) -> ZoneLimits {
    let quota = match from {
        LimitsFrom::Quota(quota) => quota,
        LimitsFrom::Claude(limits) | LimitsFrom::Codex(limits) => {
            return ZoneLimits { limits: limits.clone(), extras: Vec::new(), observed_at: None };
        }
    };
    let mut windows = Vec::new();
    let mut extras = Vec::new();
    for pool in &quota.pools {
        match scope_in(quota, agent, pool) {
            PoolScope::Plan | PoolScope::Other => {
                windows.extend(pool.meters.iter().map(|meter| window_of(meter, window_name(meter))));
            }
            PoolScope::Model(name) => {
                let current = model.is_some_and(|model| model.to_lowercase().contains(&name.to_lowercase()));
                if current || pool.meters.iter().any(marked) {
                    windows.extend(model_windows(pool, &name));
                }
            }
            PoolScope::Group(label) => {
                let current = model.is_some_and(|model| in_group(&label, model));
                if current || pool.meters.iter().any(marked) {
                    windows.extend(group_windows(pool, &label));
                }
            }
            PoolScope::Extra => {
                if pool.state == PoolState::Available {
                    extras.extend(pool.meters.iter().filter_map(extra_section));
                }
            }
        }
    }
    ZoneLimits {
        limits: Limits { windows, nearest_kind: None, overage: None },
        extras,
        observed_at: Some(EpochSeconds(quota.observed_at)),
    }
}

/// A model's pool's windows, read by its label (`Fable weekly`), with the
/// window's length after it when the pool has more than one.
fn model_windows<'a>(pool: &'a QuotaPool, name: &str) -> impl Iterator<Item = LimitWindow> + 'a {
    let label = pool.label.clone().unwrap_or_else(|| name.to_owned());
    let alone = pool.meters.len() == 1;
    pool.meters.iter().map(move |meter| {
        let shown = if alone { label.clone() } else { format!("{label} {}", window_name(meter)) };
        window_of(meter, shown)
    })
}

/// A group's windows, read by its label and the window's length
/// (`Gemini Models 5h`).
fn group_windows<'a>(pool: &'a QuotaPool, label: &'a str) -> impl Iterator<Item = LimitWindow> + 'a {
    pool.meters.iter().map(move |meter| window_of(meter, format!("{label} {}", window_name(meter))))
}

/// Whether a meter warns of itself: its status, or its share.
fn marked(meter: &QuotaMeter) -> bool {
    let status = match meter.status {
        MeterStatus::Warning | MeterStatus::Exceeded => true,
        MeterStatus::Ok | MeterStatus::Unstated | MeterStatus::Other(_) => false,
    };
    status || meter.share.is_some_and(|share| u64::from(share.percent()) >= HIGH_USAGE_PERCENT)
}

/// A quota meter as a window named `name`: `exceeded`, or a share of 100%
/// or more, reads as reached; `warning` warns; any other status, kept by
/// name, reads as unstated (decision 3).
fn window_of(meter: &QuotaMeter, name: String) -> LimitWindow {
    let reached = meter.share.is_some_and(|share| share.percent() >= 100);
    let status = match meter.status {
        MeterStatus::Exceeded => WindowStatus::Rejected,
        MeterStatus::Ok | MeterStatus::Warning | MeterStatus::Unstated | MeterStatus::Other(_) if reached => WindowStatus::Rejected,
        MeterStatus::Warning => WindowStatus::Warning,
        MeterStatus::Ok | MeterStatus::Unstated | MeterStatus::Other(_) => WindowStatus::Allowed,
    };
    LimitWindow {
        name: WindowName(name),
        used: meter.share.map(|share| Share::of_tenths(share.tenths())),
        resets_at: meter.resets_at.map(EpochSeconds),
        status,
        minutes: None,
    }
}

/// A meter's name by its window's length (spec "A limit window is named
/// by its length"): `Week` for seven days, whole hours under a day as
/// `Nh`, whole days as `Nd`, `Month` for one calendar month; else the
/// duration as sent, or, with none, the meter's id.
pub fn window_name(meter: &QuotaMeter) -> String {
    match &meter.window {
        WindowLength::Minutes(MINUTES_PER_WEEK) => "Week".into(),
        WindowLength::Minutes(minutes) if *minutes > 0 && *minutes < MINUTES_PER_DAY && minutes % MINUTES_PER_HOUR == 0 => {
            format!("{}h", minutes / MINUTES_PER_HOUR)
        }
        WindowLength::Minutes(minutes) if *minutes > 0 && minutes % MINUTES_PER_DAY == 0 => format!("{}d", minutes / MINUTES_PER_DAY),
        WindowLength::Months(1) => "Month".into(),
        WindowLength::Minutes(_) | WindowLength::Months(_) | WindowLength::Other(_) => meter.window.text(),
        WindowLength::Unstated => meter.id.clone(),
    }
}

/// Extra usage's section, for a meter with an amount used and a limit in a
/// currency: `Extra` and `$12.40 / $50.00`, over the share of the limit.
fn extra_section(meter: &QuotaMeter) -> Option<LimitSection> {
    let QuotaAmounts { used_nano: Some(used), limit_nano: Some(limit), unit: QuotaUnit::Currency(currency), .. } = meter.amounts.as_ref()?
    else {
        return None;
    };
    let share = meter.share.or_else(|| crate::agent::transcript::QuotaShare::of_amounts(*used, *limit))?;
    let percent = u64::from(share.percent());
    let label = format!("{} / {}", amount(*used, currency), amount(*limit, currency));
    let level = if marked(meter) || percent >= 100 { UsageLevel::High } else { UsageLevel::Normal };
    Some(LimitSection { name: "Extra".into(), percent, label, level })
}

/// An amount in its currency, to the cent, rounded half up: `$12.40` for
/// US dollars, `12.40 EUR` for any other.
fn amount(nano: Nano, currency: &str) -> String {
    let cents = (u128::from(nano.get()) + 5_000_000) / 10_000_000;
    let number = format!("{}.{:02}", cents / 100, cents % 100);
    if currency == "USD" { format!("${number}") } else { format!("{number} {currency}") }
}

/// One pool of a quota as the settings dialog's Usage section shows it
/// (decision 9): every pool and every meter, whatever the agent or model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionPool {
    /// Its label, else its id.
    pub name: String,
    /// Its state as sent, when it said one.
    pub state: Option<String>,
    pub description: Option<String>,
    /// Shown as plain text.
    pub url: Option<String>,
    /// Each meter with a share or a reset, named as the zone names it: by
    /// its length, a model's pool's by its label.
    pub windows: Vec<LimitWindow>,
    /// Each meter with an amount used and a limit in a currency, as
    /// `$12.40 / $50.00`.
    pub amounts: Vec<String>,
}

/// Every pool of `agent`'s `quota` for the Usage section, in the agent's
/// order, whatever the model.
pub fn section_pools(quota: &QuotaSnapshot, agent: &str) -> Vec<SectionPool> {
    quota
        .pools
        .iter()
        .map(|pool| {
            let timed = |window: &LimitWindow| window.used.is_some() || window.resets_at.is_some();
            let windows: Vec<LimitWindow> = match scope_in(quota, agent, pool) {
                PoolScope::Model(name) => model_windows(pool, &name).filter(timed).collect(),
                // A meter read as an amount isn't a window too. A group's
                // windows are named by their length alone, under the
                // pool's name.
                PoolScope::Plan | PoolScope::Extra | PoolScope::Group(_) | PoolScope::Other => pool
                    .meters
                    .iter()
                    .filter(|meter| extra_section(meter).is_none())
                    .map(|meter| window_of(meter, window_name(meter)))
                    .filter(timed)
                    .collect(),
            };
            SectionPool {
                name: pool.label.clone().unwrap_or_else(|| pool.id.clone()),
                state: (!pool.state.is_unstated()).then(|| pool.state.as_str().to_owned()),
                description: pool.description.clone(),
                url: pool.url.clone(),
                windows,
                amounts: pool.meters.iter().filter_map(extra_section).map(|section| section.label).collect(),
            }
        })
        .collect()
}

/// The shortest time between two of a zone's asks for its limits.
pub const ASK_EVERY: u64 = 60;

/// What a `QUOTA_READ` names to read `profile`'s limits with (OpenSpec
/// change `agents-usage-antigravity`, decisions 1 and 4): its name, its
/// program and its environment, for an agent profile whose program is
/// `agy`; none for any other. The Usage section names each such profile
/// of a host, and a zone its own beside its session.
pub fn quota_reader(profile: &crate::config::Profile) -> Option<brindle_remote_protocol::client::QuotaReader> {
    if profile.kind() != crate::config::ProfileKind::Agent {
        return None;
    }
    let program = profile.command.as_deref().filter(|program| brindle_remote_protocol::client::names_agy(program))?;
    Some(brindle_remote_protocol::client::QuotaReader {
        profile: profile.name.clone(),
        program: program.to_owned(),
        env: profile.env.clone(),
    })
}

/// When a zone asks its host to read its agent's limits by the agent's
/// own CLI (OpenSpec change `agents-usage-antigravity`, decision 4): only
/// for Antigravity (its program is `agy`), when the zone is shown and when
/// a turn ends while it is shown, never while hidden, and at most once an
/// [`ASK_EVERY`]. Pure: the zone, told by its workspace whether it shows,
/// says what happened and when (`fcis R2`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuotaAsk {
    /// The agent's limits are read this way.
    reads: bool,
    /// When it last asked.
    last: Option<EpochSeconds>,
    /// A turn runs, as the zone last saw.
    running: bool,
}

impl QuotaAsk {
    /// The asks of a zone whose agent runs `program`.
    pub fn for_program(program: &str) -> Self {
        Self { reads: brindle_remote_protocol::client::names_agy(program), last: None, running: false }
    }

    /// The zone's agent runs `program` now (a restart or a continue may
    /// run another profile's).
    pub fn set_program(&mut self, program: &str) {
        self.reads = brindle_remote_protocol::client::names_agy(program);
    }

    /// The conversation's turn is `turn` now: whether a turn that ran
    /// ended (or failed) since the last look, for an agent read this way.
    pub fn turn_is(&mut self, turn: &TurnState) -> bool {
        let (running, ended) = match turn {
            TurnState::Working | TurnState::Blocked | TurnState::Cancelling => (true, false),
            TurnState::Ended { .. } | TurnState::Failed { .. } => (false, self.running),
            TurnState::Idle => (false, false),
        };
        self.running = running;
        ended && self.reads
    }

    /// The zone was shown at `now`: whether it asks.
    pub fn shown(&self, now: EpochSeconds) -> bool {
        self.due(now)
    }

    /// A turn ended at `now`, the zone `shown` or not: whether it asks.
    pub fn turn_ended(&self, shown: bool, now: EpochSeconds) -> bool {
        shown && self.due(now)
    }

    /// Whether an ask went.
    #[cfg(test)]
    pub fn asked(&self) -> bool {
        self.last.is_some()
    }

    /// The ask went at `now`: the next waits [`ASK_EVERY`]. One that
    /// couldn't go (no link, no session yet) isn't counted.
    pub fn sent(&mut self, now: EpochSeconds) {
        self.last = Some(now);
    }

    fn due(&self, now: EpochSeconds) -> bool {
        // A clock set back asks again rather than waiting it out.
        self.reads && self.last.is_none_or(|last| now.0.checked_sub(last.0).is_none_or(|age| age >= ASK_EVERY))
    }
}

/// What a window from a read at `observed_at` adds at `now` (spec "A limit
/// read long ago is marked"): ` · read 7h ago` past [`STALE_AFTER`], in
/// whole hours under a day and whole days from a day; nothing otherwise.
pub fn stale_note(observed_at: Option<EpochSeconds>, now: EpochSeconds) -> Option<String> {
    let age = now.0.checked_sub(observed_at?.0)?;
    if age <= STALE_AFTER {
        return None;
    }
    let (count, unit, _) = time_left(age);
    Some(format!(" · read {count}{unit} ago"))
}

/// The words of a turn refused at a limit (spec "A turn refused at a limit
/// says so"): `Usage limit reached`, then the window's name in brackets
/// when the conversation's quota has the meter the refusal names, then the
/// time to the reset when it is after `now`; with no `now` (a caller with
/// no clock), never the reset.
pub fn limit_reached_words(limit: &LimitHit, quota: Option<&QuotaSnapshot>, now: Option<EpochSeconds>) -> String {
    let mut words = String::from("Usage limit reached");
    let meter = quota
        .zip(limit.pool.as_deref())
        .and_then(|(quota, pool)| quota.pool(pool))
        .zip(limit.meter.as_deref())
        .and_then(|(pool, meter)| pool.meters.iter().find(|candidate| candidate.id == meter));
    if let Some(meter) = meter {
        words.push_str(&format!(" ({})", window_name(meter)));
    }
    if let Some((reset, now)) = limit.resets_at.zip(now).filter(|(reset, now)| *reset > now.0) {
        let (count, unit, _) = time_left(reset - now.0);
        words.push_str(&format!(" · resets {count}{unit}"));
    }
    words
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::agent::model::limits::{limit_sections, limits_note};

    const CLAUDE: &str = "@agentclientprotocol/claude-agent-acp";
    const CODEX: &str = "@agentclientprotocol/codex-acp";
    const NOW: u64 = 1_797_570_000;

    fn snapshot(pools: serde_json::Value) -> QuotaSnapshot {
        QuotaSnapshot::from_value(&json!({"source": "acp", "observed_at": NOW, "pools": pools})).expect("a snapshot")
    }

    /// A meter in the transcript's form; `status` left out when empty.
    fn meter(id: &str, window: &str, share: u32, resets_in: u64, status: &str) -> serde_json::Value {
        let mut meter = json!({"id": id, "window": window, "share": share, "resets_at": NOW + resets_in});
        if !status.is_empty() {
            meter["status"] = json!(status);
        }
        meter
    }

    fn pool(id: &str) -> QuotaPool {
        serde_json::from_value(json!({"id": id})).expect("a pool")
    }

    fn bare_meter(window: Option<&str>) -> QuotaMeter {
        let mut meter = json!({"id": "primary"});
        if let Some(window) = window {
            meter["window"] = json!(window);
        }
        serde_json::from_value(meter).expect("a meter")
    }

    /// Claude's three pools as its 0.118.1 answer holds them, the Fable
    /// meter at `fable` tenths.
    fn claude(fable: u32) -> QuotaSnapshot {
        snapshot(json!([
            {"id": "plan", "label": "Plan usage", "state": "available", "meters": [
                meter("five_hour", "PT5H", 109, 2 * 3_600 + 600, "ok"),
                meter("seven_day", "P7D", 14, 6 * 86_400, "ok"),
            ]},
            {"id": "seven_day_fable", "label": "Fable weekly", "state": "available", "meters": [
                meter("seven_day", "P7D", fable, 3 * 86_400 + 60, ""),
            ]},
            {"id": "extra_usage", "label": "Extra usage", "description": "Disabled by your organization",
             "state": "unavailable", "meters": []},
        ]))
    }

    fn details(quota: Option<QuotaSnapshot>, usage: serde_json::Value, files: serde_json::Value) -> SessionDetails {
        let object = |value: serde_json::Value| match value {
            serde_json::Value::Object(map) => map,
            other => panic!("{other}"),
        };
        SessionDetails { quota, usage: object(usage), files: object(files), ..SessionDetails::default() }
    }

    fn names(zone: &ZoneLimits) -> Vec<String> {
        zone.limits.windows.iter().map(|window| window.name.0.clone()).collect()
    }

    fn labels(zone: &ZoneLimits) -> Vec<String> {
        limit_sections(&zone.limits, EpochSeconds(NOW))
            .into_iter()
            .chain(zone.extras.iter().cloned())
            .map(|section| format!("{} {}", section.name, section.label))
            .collect()
    }

    #[test]
    fn the_quota_is_chosen_over_claudes_and_codexs_reports_and_never_merged() {
        let claude_limit = json!({"_meta": {"_claude/rateLimit": {"unifiedWindows": {"five_hour": {"utilization": 0.3, "resetsAt": NOW + 100}}}}});
        let codex_files = json!({"codex": {"rate_limits": {"primary": {"used_percent": 16.0, "window_minutes": 43_200, "resets_at": NOW + 100}}}});
        let quota = claude(0);
        let both = details(Some(quota.clone()), claude_limit.clone(), codex_files.clone());
        let from = limits_of(&both).expect("limits");
        assert_eq!((from.word(), &from), ("quota", &LimitsFrom::Quota(&quota)));
        // Borrowed from the conversation, not copied per render (review L4).
        assert!(matches!(from, LimitsFrom::Quota(held) if both.quota.as_ref().is_some_and(|kept| std::ptr::eq(held, kept))));
        let zone = zone_windows(&from, CLAUDE, Some("claude-sonnet-5-5"));
        assert_eq!(names(&zone), ["5h", "Week"], "the quota's alone");
        let claude_only = details(None, claude_limit, codex_files.clone());
        assert_eq!(limits_of(&claude_only).map(|from| from.word()), Some("claude"));
        assert_eq!(limits_of(&details(None, json!({}), codex_files)).map(|from| from.word()), Some("codex"));
        assert_eq!(limits_of(&SessionDetails::default()), None);
    }

    #[test]
    fn claudes_and_codexs_pools_are_scoped_by_their_table() {
        assert_eq!(scope_of(CLAUDE, &pool("plan")), PoolScope::Plan);
        assert_eq!(scope_of(CLAUDE, &pool("extra_usage")), PoolScope::Extra);
        assert_eq!(scope_of(CLAUDE, &pool("seven_day_fable")), PoolScope::Model("fable".into()));
        assert_eq!(scope_of(CLAUDE, &pool("seven_day_")), PoolScope::Other);
        assert_eq!(scope_of(CLAUDE, &pool("codex")), PoolScope::Other);
        assert_eq!(scope_of(CODEX, &pool("codex")), PoolScope::Plan);
        assert_eq!(scope_of("codex-acp", &pool("credits")), PoolScope::Extra);
        assert_eq!(scope_of("Copilot", &pool("plan")), PoolScope::Other, "a new agent's pools show in full");
    }

    /// Antigravity's two groups as `agy usage` reads them, Gemini's
    /// five-hour window at `gemini` tenths, the other group's five-hour one
    /// with no reset (its share is whole).
    fn agy(gemini: u32) -> QuotaSnapshot {
        let mut meter_without_reset = meter("Five Hour Limit Remaining", "PT5H", 0, 0, "");
        meter_without_reset.as_object_mut().unwrap().remove("resets_at");
        QuotaSnapshot::from_value(&json!({"source": "agy_cli", "observed_at": NOW, "pools": [
            {"id": "Gemini Models", "label": "Gemini Models", "meters": [
                meter("Weekly Limit Remaining", "P7D", 730, 4 * 86_400, ""),
                meter("Five Hour Limit Remaining", "PT5H", gemini, 3_600, ""),
            ]},
            {"id": "Claude and GPT models", "label": "Claude and GPT models", "meters": [
                meter("Weekly Limit Remaining", "P7D", 500, 86_400, ""),
                meter_without_reset,
            ]},
        ]}))
        .expect("a snapshot")
    }

    #[test]
    fn a_models_group_is_named_by_its_labels_words() {
        assert!(in_group("Gemini Models", "gemini-3-pro"));
        assert!(in_group("Claude and GPT models", "claude-sonnet-5-5"));
        assert!(in_group("Claude and GPT models", "gpt-5"));
        assert!(!in_group("Gemini Models", "claude-opus-5-5-low"));
        assert!(!in_group("Claude and GPT models", "gemini-4-neon-high"), "`and` and `models` name nothing");
        assert_eq!(group_words("Claude and GPT models"), ["claude", "gpt"]);
    }

    #[test]
    fn antigravitys_groups_show_under_their_model_or_when_marked() {
        let quota = agy(210);
        let under_gemini = zone_windows(&LimitsFrom::Quota(&quota), "Antigravity ACP Server", Some("gemini-3-pro"));
        assert_eq!(names(&under_gemini), ["Gemini Models Week", "Gemini Models 5h"]);
        assert_eq!(labels(&under_gemini), ["Gemini Models Week 73% · resets 4d", "Gemini Models 5h 21% · resets 1h"]);
        // The other group's window with no reset is left out of the zone.
        let under_claude = zone_windows(&LimitsFrom::Quota(&quota), "Antigravity ACP Server", Some("claude-sonnet-5-5"));
        assert_eq!(names(&under_claude), ["Claude and GPT models Week", "Claude and GPT models 5h"]);
        assert_eq!(labels(&under_claude), ["Claude and GPT models Week 50% · resets 1d"]);
        // Another group shows only when marked.
        let marked = zone_windows(&LimitsFrom::Quota(&agy(950)), "Antigravity ACP Server", Some("gpt-5"));
        assert_eq!(names(&marked)[..2], ["Gemini Models Week", "Gemini Models 5h"]);
        assert_eq!(names(&zone_windows(&LimitsFrom::Quota(&quota), "Antigravity ACP Server", None)), Vec::<String>::new());
        // The section shows every group, its windows by their length.
        let section = section_pools(&quota, "Antigravity ACP Server");
        assert_eq!(section[0].name, "Gemini Models");
        assert_eq!(section[0].windows.iter().map(|window| window.name.0.as_str()).collect::<Vec<_>>(), ["Week", "5h"]);
        assert_eq!(section[1].windows.len(), 2, "the section shows the window with no reset");
    }

    #[test]
    fn a_zone_asks_for_antigravitys_limits_when_shown_and_at_a_shown_turns_end_once_a_minute() {
        let mut ask = QuotaAsk::for_program("/usr/local/bin/agy");
        assert!(ask.shown(EpochSeconds(NOW)));
        assert!(ask.shown(EpochSeconds(NOW + 1)), "an ask that couldn't go isn't counted");
        ask.sent(EpochSeconds(NOW));
        assert!(!ask.turn_ended(true, EpochSeconds(NOW + 59)), "at most once a minute");
        assert!(!ask.turn_ended(false, EpochSeconds(NOW + 60)), "never while hidden");
        assert!(ask.turn_ended(true, EpochSeconds(NOW + 60)));
        ask.sent(EpochSeconds(NOW + 60));
        assert!(!ask.shown(EpochSeconds(NOW + 61)));
        assert!(ask.shown(EpochSeconds(NOW + 200)));
        assert!(ask.shown(EpochSeconds(NOW)), "a clock set back asks again");
        ask.set_program("claude-agent-acp");
        assert!(!ask.shown(EpochSeconds(NOW + 500)), "another agent's limits aren't read this way");
    }

    #[test]
    fn a_turn_end_is_a_turn_that_ran_and_ended_or_failed() {
        let mut ask = QuotaAsk::for_program(r"C:\npm\agy.cmd");
        assert!(!ask.turn_is(&TurnState::Ended { stop: crate::agent::transcript::StopReason::EndTurn }), "none ran");
        assert!(!ask.turn_is(&TurnState::Working));
        assert!(!ask.turn_is(&TurnState::Blocked));
        assert!(ask.turn_is(&TurnState::failed("refused")));
        assert!(!ask.turn_is(&TurnState::failed("refused")), "seen once");
        assert!(!ask.turn_is(&TurnState::Idle));
        let mut other = QuotaAsk::for_program("codex-acp");
        other.turn_is(&TurnState::Working);
        assert!(!other.turn_is(&TurnState::failed("x")), "not read this way");
    }

    #[test]
    fn a_models_window_shows_under_its_model_or_when_marked() {
        let under_sonnet = zone_windows(&LimitsFrom::Quota(&claude(120)), CLAUDE, Some("claude-sonnet-5-5"));
        assert_eq!(names(&under_sonnet), ["5h", "Week"]);
        let under_fable = zone_windows(&LimitsFrom::Quota(&claude(120)), CLAUDE, Some("claude-FABLE-5"));
        assert_eq!(labels(&under_fable), ["5h 10% · resets 2h", "Week 1% · resets 6d", "Fable weekly 12% · resets 3d"]);
        let warns = zone_windows(&LimitsFrom::Quota(&claude(850)), CLAUDE, Some("claude-sonnet-5-5"));
        let sections = limit_sections(&warns.limits, EpochSeconds(NOW));
        assert_eq!((sections[2].name.as_str(), sections[2].level), ("Fable weekly", UsageLevel::High));
        assert_eq!(names(&zone_windows(&LimitsFrom::Quota(&claude(120)), CLAUDE, None)), ["5h", "Week"]);
    }

    #[test]
    fn extra_usage_reads_its_amounts_while_available_and_a_pool_without_meters_shows_nothing() {
        let extra = |state: &str| {
            snapshot(json!([
                {"id": "extra_usage", "state": state, "meters": [{"id": "spend",
                    "amounts": {"used_nano": 12_400_000_000_u64, "limit_nano": 50_000_000_000_u64, "unit": "USD"}}]},
                {"id": "credits", "state": "exhausted", "meters": []},
            ]))
        };
        let zone = zone_windows(&LimitsFrom::Quota(&extra("available")), CLAUDE, None);
        assert_eq!(
            zone.extras,
            [LimitSection { name: "Extra".into(), percent: 24, label: "$12.40 / $50.00".into(), level: UsageLevel::Normal }]
        );
        assert!(zone.limits.windows.is_empty(), "credits without meters show nothing");
        assert!(zone_windows(&LimitsFrom::Quota(&extra("unavailable")), CLAUDE, None).extras.is_empty());
        assert!(zone_windows(&LimitsFrom::Quota(&claude(0)), CLAUDE, None).extras.is_empty(), "turned off");
    }

    #[test]
    fn statuses_mark_and_reach_and_an_unknown_one_reads_as_unstated() {
        let quota = snapshot(json!([{"id": "codex", "state": "available", "meters": [
            meter("a", "PT5H", 300, 3_600, "ok"),
            meter("b", "P7D", 600, 3 * 86_400, "warning"),
            meter("c", "PT5H", 1_000, 1_800, "exceeded"),
            meter("d", "PT5H", 1_200, 1_800, "ok"),
            meter("e", "PT5H", 100, 1_800, "throttled"),
        ]}]));
        let zone = zone_windows(&LimitsFrom::Quota(&quota), CODEX, None);
        let sections = limit_sections(&zone.limits, EpochSeconds(NOW));
        let shown: Vec<(String, UsageLevel)> =
            sections.iter().map(|section| (format!("{} {}", section.name, section.label), section.level)).collect();
        assert_eq!(
            shown,
            [
                ("5h 30% · resets 1h".to_string(), UsageLevel::Normal),
                ("Week 60% · resets 3d".to_string(), UsageLevel::High),
                ("5h limit reached · resets 30m".to_string(), UsageLevel::High),
                ("5h limit reached · resets 30m".to_string(), UsageLevel::High),
                ("5h 10% · resets 30m".to_string(), UsageLevel::Normal),
            ]
        );
        let row = limits_note(&zone.limits, EpochSeconds(NOW)).shown.expect("a window shows");
        assert_eq!(row.label, "5h limit reached · resets 30m");
    }

    #[test]
    fn windows_are_named_by_their_length() {
        let named = |window: &str| window_name(&bare_meter(Some(window)));
        assert_eq!(named("PT5H"), "5h");
        assert_eq!(named("PT1H"), "1h");
        assert_eq!(named("P7D"), "Week");
        assert_eq!(named("P1W"), "Week");
        assert_eq!(named("P30D"), "30d");
        assert_eq!(named("P1M"), "Month");
        assert_eq!(named("PT90M"), "PT90M", "an odd length as sent");
        assert_eq!(named("P2M"), "P2M");
        assert_eq!(named("soon"), "soon");
        assert_eq!(window_name(&bare_meter(None)), "primary");
    }

    #[test]
    fn the_section_shows_every_pool_and_meter_with_a_bare_pools_state() {
        let pools = section_pools(&claude(120), CLAUDE);
        let summary: Vec<(String, Option<String>, Vec<String>)> = pools
            .iter()
            .map(|pool| (pool.name.clone(), pool.state.clone(), pool.windows.iter().map(|window| window.name.0.clone()).collect()))
            .collect();
        assert_eq!(
            summary,
            [
                ("Plan usage".to_string(), Some("available".to_string()), vec!["5h".to_string(), "Week".to_string()]),
                ("Fable weekly".to_string(), Some("available".to_string()), vec!["Fable weekly".to_string()]),
                ("Extra usage".to_string(), Some("unavailable".to_string()), Vec::new()),
            ]
        );
        assert_eq!(pools[1].windows[0].used.map(|used| used.percent()), Some(12), "whatever the model");
        assert_eq!(pools[2].description.as_deref(), Some("Disabled by your organization"));
        let extra = snapshot(json!([{"id": "extra_usage", "state": "available", "meters": [{"id": "spend",
            "amounts": {"used_nano": 1_000_000_000_u64, "limit_nano": 20_000_000_000_u64, "unit": "EUR"}}]}]));
        let extra = section_pools(&extra, CLAUDE);
        assert_eq!((extra[0].amounts.as_slice(), extra[0].windows.len()), (["1.00 EUR / 20.00 EUR".to_string()].as_slice(), 0));
    }

    /// Codex's answer as the Windows session's probe saw it (codex-acp
    /// 2.16.1, 2026-12-19): `codex`'s `primary` with no status at 17%, and
    /// `credits` exhausted with no meters while turns succeed. The
    /// exhausted pool is shown as the agent says, and reads as no limit
    /// reached in the zone or the section.
    #[test]
    fn an_exhausted_pool_without_meters_reads_as_no_limit_reached() {
        let quota = snapshot(json!([
            {"id": "codex", "state": "available", "meters": [
                {"id": "primary", "label": "30d limit", "window": "P30D", "share": 170, "resets_at": NOW + 6 * 86_400}]},
            {"id": "credits", "label": "Credits", "state": "exhausted", "meters": []},
        ]));
        let zone = zone_windows(&LimitsFrom::Quota(&quota), CODEX, Some("gpt-5.5-codex"));
        assert_eq!(labels(&zone), ["30d 17% · resets 6d"]);
        assert!(zone.limits.windows.iter().all(|window| window.status == WindowStatus::Allowed), "{:?}", zone.limits.windows);
        let sections = limit_sections(&zone.limits, EpochSeconds(NOW));
        assert!(sections.iter().all(|section| section.level == UsageLevel::Normal));
        let row = limits_note(&zone.limits, EpochSeconds(NOW)).shown.expect("a window shows");
        assert_eq!((row.label.as_str(), row.level), ("30d 17% · resets 6d", UsageLevel::Normal));
        let pools = section_pools(&quota, CODEX);
        let credits = &pools[1];
        assert_eq!((credits.name.as_str(), credits.state.as_deref()), ("Credits", Some("exhausted")));
        assert!(credits.windows.is_empty() && credits.amounts.is_empty(), "{credits:?}");
        assert_eq!(pools[0].windows.iter().map(|window| window.status.clone()).collect::<Vec<_>>(), [WindowStatus::Allowed]);
    }

    /// Claude's push under `haiku` with the Fable pool's share in decimals
    /// (the Windows session's probe, 2026-12-19): the zone leaves another
    /// model's pool out while it isn't marked, and the section shows it as
    /// sent, its share rounded down.
    #[test]
    fn another_models_pool_with_a_decimal_share_shows_in_the_section_as_sent() {
        let quota = claude(27);
        let zone = zone_windows(&LimitsFrom::Quota(&quota), CLAUDE, Some("claude-haiku-5"));
        assert_eq!(names(&zone), ["5h", "Week"]);
        let pools = section_pools(&quota, CLAUDE);
        assert_eq!(pools[1].name, "Fable weekly");
        assert_eq!(pools[1].windows.iter().map(|window| window.used.map(|used| used.percent())).collect::<Vec<_>>(), [Some(2)]);
    }

    #[test]
    fn a_read_past_six_hours_says_how_long_ago() {
        let at = Some(EpochSeconds(NOW));
        assert_eq!(stale_note(at, EpochSeconds(NOW + 5 * 60)), None);
        assert_eq!(stale_note(at, EpochSeconds(NOW + STALE_AFTER)), None);
        assert_eq!(stale_note(at, EpochSeconds(NOW + 7 * 3_600 + 600)).as_deref(), Some(" · read 7h ago"));
        assert_eq!(stale_note(at, EpochSeconds(NOW + 2 * 86_400 + 5)).as_deref(), Some(" · read 2d ago"));
        assert_eq!(stale_note(None, EpochSeconds(NOW + 86_400)), None, "no read time, the other sources");
        assert_eq!(stale_note(at, EpochSeconds(NOW - 10)), None, "a read in the future");
    }

    #[test]
    fn a_refusal_names_its_window_and_reset_when_it_can() {
        let quota = claude(0);
        let hit = LimitHit { pool: Some("plan".into()), meter: Some("five_hour".into()), resets_at: Some(NOW + 2 * 3_600 + 600) };
        let now = Some(EpochSeconds(NOW));
        assert_eq!(limit_reached_words(&hit, Some(&quota), now), "Usage limit reached (5h) · resets 2h");
        assert_eq!(limit_reached_words(&hit, None, now), "Usage limit reached · resets 2h");
        let unknown = LimitHit { meter: Some("hourly".into()), ..hit.clone() };
        assert_eq!(limit_reached_words(&unknown, Some(&quota), now), "Usage limit reached · resets 2h");
        assert_eq!(limit_reached_words(&LimitHit::default(), Some(&quota), now), "Usage limit reached");
        let later = Some(EpochSeconds(NOW + 3 * 3_600));
        assert_eq!(limit_reached_words(&hit, Some(&quota), later), "Usage limit reached (5h)", "passed");
        assert_eq!(limit_reached_words(&hit, Some(&quota), None), "Usage limit reached (5h)", "no clock");
    }
}
