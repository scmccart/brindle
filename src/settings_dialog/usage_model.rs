//! The settings dialog's Usage section, its model (OpenSpec change
//! `agents-usage-ledger`, decision 13): the period, the hosts asked and
//! their answers, the rows each host's ledger gives, the sum of the hosts
//! that answered, and the limits each profile's agent last reported.
//!
//! Pure (`fcis R1`): the view gathers the hosts, asks each on the
//! background executor and hands the answers in with the ask they answer;
//! today and `now` come in as arguments. The figures are Brindle's count;
//! the limits are the agents' own, parsed by the zone's `claude_limits` and
//! `codex_limits` and shown as reported, never recomputed (decision 5).

use std::collections::BTreeMap;

use brindle_remote_protocol::client::{QuotaReader, UsageFigures, UsageLedger, UsageLimits};

use crate::config::{Config, ProfileBilling, ProfileKind};

use crate::agent::model::{
    EpochSeconds, LimitWindow, STALE_AFTER, SectionPool, Spend, WindowStatus, claude_limits, codex_limits, nano_label,
    section_pools, short_tokens, spend_label, time_left,
};
use crate::agent::transcript::QuotaSnapshot;
use crate::server::Host;
use crate::server::hosts::HostState;
use crate::server::client::UsageError;

/// What an absent figure shows: no agent reported it, which is not zero.
pub const ABSENT: &str = "\u{2014}";

const SECONDS_PER_DAY: u64 = 86_400;

/// A UTC day, as days since 1970-01-01: what `USAGE.since` counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day(pub u32);

impl Day {
    /// The UTC day `now` falls in.
    pub fn of(now: EpochSeconds) -> Self {
        Self(u32::try_from(now.0 / SECONDS_PER_DAY).unwrap_or(u32::MAX))
    }

    /// The day's UTC calendar date: year, month (1 to 12) and day of the
    /// month.
    pub fn civil(self) -> (u64, u64, u64) {
        civil_date(u64::from(self.0))
    }

    /// The day of the UTC calendar date `year`-`month`-`date` (a date
    /// before 1970 is the first day).
    pub fn from_civil(year: u64, month: u64, date: u64) -> Self {
        Self(u32::try_from(days_from_civil(year, month, date)).unwrap_or(u32::MAX))
    }

    /// The first day of the month this day is in.
    fn month_start(self) -> Self {
        let (year, month, _) = self.civil();
        Self::from_civil(year, month, 1)
    }

    /// The day as a date, `2026-12-13`.
    pub fn date_label(self) -> String {
        let (year, month, date) = self.civil();
        format!("{year}-{month:02}-{date:02}")
    }
}

/// The period the totals cover (decision 10; `agents-billing-plan`,
/// decision 4 adds the two months).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Period {
    ThisMonth,
    LastMonth,
    #[default]
    Days7,
    Days30,
    Days90,
    AllTime,
}

/// The UTC days a period covers, both ends included: none for the first
/// day is all time's, none for the last is today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub since: Option<Day>,
    pub until: Option<Day>,
}

impl Period {
    pub const ALL: [Self; 6] =
        [Self::ThisMonth, Self::LastMonth, Self::Days7, Self::Days30, Self::Days90, Self::AllTime];

    /// The period as the choice names it.
    pub fn label(self) -> &'static str {
        match self {
            Self::ThisMonth => "This month",
            Self::LastMonth => "Last month",
            Self::Days7 => "7 days",
            Self::Days30 => "30 days",
            Self::Days90 => "90 days",
            Self::AllTime => "All time",
        }
    }

    /// The days of the period as of `today`: N days are the N UTC days
    /// ending today, a month is its UTC calendar month (this one to today).
    /// All time has no first day, and includes the rows merged past the
    /// ledger's bound.
    pub fn span(self, today: Day) -> Span {
        let days = |days: u32| Span { since: Some(Day(today.0.saturating_sub(days - 1))), until: None };
        match self {
            Self::ThisMonth => Span { since: Some(today.month_start()), until: None },
            Self::LastMonth => {
                let this = today.month_start();
                Span { since: Some(Day(this.0.saturating_sub(1)).month_start()), until: Some(Day(this.0.saturating_sub(1))) }
            }
            Self::Days7 => days(7),
            Self::Days30 => days(30),
            Self::Days90 => days(90),
            Self::AllTime => Span { since: None, until: None },
        }
    }
}

/// Where a host's answer stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostAnswer {
    /// Asked, not answered yet.
    Waiting,
    Answered(UsageLedger),
    /// Not asked: offline or connecting, with why. The section never
    /// connects to read a ledger.
    Offline(String),
    /// Its server keeps no ledger (an older one, or no state folder).
    NoLedger,
    /// It refused, or the link failed or took too long, saying why.
    Failed(String),
}

impl HostAnswer {
    /// The answer a connection's request gave.
    pub fn of(result: Result<UsageLedger, UsageError>) -> Self {
        match result {
            Ok(ledger) => Self::Answered(ledger),
            Err(UsageError::NotOffered) => Self::NoLedger,
            Err(UsageError::Failed(why)) => Self::Failed(why),
        }
    }
}

/// A host the section lists, and its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostUsage {
    pub host: Host,
    /// The host as the section names it (`this machine`, `dev@A8`).
    pub name: String,
    pub answer: HostAnswer,
    /// The limits its `QUOTA` answered with, which replace its ledger's
    /// (OpenSpec change `agents-quota-status`, decision 10).
    pub fresh: Option<Vec<UsageLimits>>,
}

/// The section's state: the period, which ask is current, and the hosts.
#[derive(Debug, Clone, Default)]
pub struct UsageModel {
    period: Period,
    /// The current ask; an answer to an earlier one is dropped.
    asked: u64,
    hosts: Vec<HostUsage>,
    /// The `billing` each agent profile sets, as of the ask
    /// (`agents-billing-plan`, decision 7).
    set_billing: Vec<SetBilling>,
}

/// An agent profile that sets its `billing`, and the host its agents run
/// on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetBilling {
    pub host: Host,
    pub profile: String,
    pub billing: ProfileBilling,
}

/// The agent profiles of `config` that set `billing` to something but
/// `auto`, each with the host it runs on; a profile whose remote can't be
/// used targets no host.
pub fn set_billings(config: &Config) -> Vec<SetBilling> {
    config
        .profiles
        .iter()
        .filter(|profile| profile.kind() == ProfileKind::Agent && profile.billing() != ProfileBilling::Auto)
        .filter_map(|profile| {
            let host = Host::of(config, profile).ok()?;
            Some(SetBilling { host, profile: profile.name.clone(), billing: profile.billing() })
        })
        .collect()
}

/// A conversation of the period as the section's list shows it (OpenSpec
/// change `agents-billing-plan`, decision 5): its whole totals, not the
/// period's share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownConversation {
    /// The conversation's title, else `Untitled`, cut to
    /// [`MAX_TITLE_CHARS`].
    pub title: String,
    pub profile: String,
    pub no_current_profile: bool,
    /// The model most of its tokens went to, else `Unknown model`.
    pub model: String,
    /// The UTC date it last reported, `2026-12-13`.
    pub last_day: String,
    pub figures: ShownFigures,
}

/// What a host's conversations list holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConversationList {
    /// The newest first, and how many more the period had.
    Listed { rows: Vec<ShownConversation>, more: u32 },
    /// The host's core is older than this Brindle and can't list them
    /// (`agents-billing-plan`, decision 8).
    Unsupported,
}

impl ConversationList {
    /// The figures of the conversations listed.
    pub fn figures(&self) -> impl Iterator<Item = &ShownFigures> {
        match self {
            Self::Listed { rows, .. } => rows.as_slice(),
            Self::Unsupported => &[],
        }
        .iter()
        .map(|row| &row.figures)
    }
}

/// How long a conversation's title the list shows; the title is the
/// agent's own text.
pub const MAX_TITLE_CHARS: usize = 80;

/// The longest plan text the section shows; the label comes from the agent.
pub const MAX_PLAN_CHARS: usize = 64;

/// `text` cut to `max` characters, an ellipsis ending one that was cut, and
/// its line breaks read as spaces.
fn bounded(text: &str, max: usize) -> String {
    let flat: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let flat = flat.trim();
    match flat.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", flat[..end].trim_end()),
        None => flat.to_string(),
    }
}

/// A token count: short as the table draws it (`12.3M`, as the zone's
/// context reads one), and exact for assistive technology and the dump
/// (`12,345,678`); both [`ABSENT`] when no agent reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownTokens {
    pub short: String,
    pub exact: String,
}

impl ShownTokens {
    fn of(count: Option<u64>) -> Self {
        match count {
            None => Self { short: ABSENT.to_string(), exact: ABSENT.to_string() },
            Some(count) => Self { short: short_tokens(count), exact: thousands(count) },
        }
    }
}

/// A row's figures as the table shows them, each [`ABSENT`] when no agent
/// reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownFigures {
    pub input: ShownTokens,
    pub output: ShownTokens,
    pub cache_read: ShownTokens,
    pub cache_write: ShownTokens,
    pub thinking: ShownTokens,
    /// All its tokens ([`all_tokens`]).
    pub tokens: ShownTokens,
    pub requests: String,
    pub turns: String,
    /// What was billed per use (an API key, a cloud provider, a gateway):
    /// one amount per currency, never summed across them, joined by `, `.
    pub billed: String,
    /// What a subscription's use would cost at list prices (OpenSpec change
    /// `agents-billing-plan`): not what was billed.
    pub list_price: String,
    /// A cost reported without how it is paid for (an agent that says
    /// nothing of its login, or an older core's ledger).
    pub cost: String,
    /// Copilot's AI credits.
    pub credits: String,
    /// Copilot's premium requests.
    pub premium: String,
}

impl ShownFigures {
    /// Whether no agent reported any of them.
    pub fn is_empty(&self) -> bool {
        Figure::TOTALS.into_iter().all(|figure| figure.exact(self) == ABSENT)
    }
}

/// What a row of the table is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowLabel {
    /// A profile's agent and model.
    Row {
        /// The profile the conversations were started with, else
        /// `No profile`.
        profile: String,
        /// The name is no current profile (renamed or deleted).
        no_current_profile: bool,
        /// The agent's title, else its name, else `Unknown agent`.
        agent: String,
        /// The model, else `Unknown model`.
        model: String,
    },
    /// The rows the host's reply left out, summed (its `more`).
    More { rows: u32 },
}

/// A row of the totals table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownRow {
    /// The host's index in [`UsageModel::hosts`].
    pub host: usize,
    pub label: RowLabel,
    pub figures: ShownFigures,
}

/// The sum of the hosts whose totals are the period's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownSum {
    pub figures: ShownFigures,
    /// How many hosts gave the period's totals, and so count in it: an
    /// answered one whose core can't total a calendar month doesn't.
    pub covered: usize,
    /// How many hosts the section lists.
    pub listed: usize,
}

impl ShownSum {
    /// Which hosts it is the sum of, as its description says.
    pub fn covers(&self) -> String {
        let hosts = if self.listed == 1 { "host" } else { "hosts" };
        format!("The sum of {} of the {} {hosts} listed.", self.covered, self.listed)
    }
}

/// A limit window as the agent reported it, and whether its reset has
/// passed (the zone drops such a window; the section marks it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownWindow {
    pub window: LimitWindow,
    pub expired: bool,
}

/// What the section could read of a reported limits value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LimitsRead {
    /// Its windows, in the agent's order, and Codex's credit balance when
    /// it is a number (as sent).
    Read { windows: Vec<ShownWindow>, balance: Option<String> },
    /// The agent's quota (OpenSpec change `agents-quota-status`, decision
    /// 9): every pool, its windows each marked when their reset passed.
    Pools { pools: Vec<ShownPool> },
    /// A source this build doesn't know, or a value its parser reads
    /// nothing from, named by its source.
    Unread { source: String },
    /// No read of the profile's limits was ever kept: only its failure
    /// (OpenSpec change `agents-usage-antigravity`, decision 5).
    NoRead,
}

/// A profile's last read of its limits that failed, as the section shows
/// it (`agents-usage-antigravity`, decision 5): when, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownFailure {
    pub at: EpochSeconds,
    pub reason: String,
}

/// The Antigravity profiles (their program is `agy`) of `config` whose
/// agents run on `host`, as the readers the section's `QUOTA_READ` names
/// (OpenSpec change `agents-usage-antigravity`, decision 4): each with its
/// program and its own `env`, which the host puts over its own. A profile
/// whose remote can't be used targets no host. Each is the zone's own
/// reader of that profile (`agent::model::quota_reader`).
pub fn quota_readers(config: &Config, host: &Host) -> Vec<QuotaReader> {
    config
        .profiles
        .iter()
        .filter(|profile| Host::of(config, profile).is_ok_and(|on| on == *host))
        .filter_map(crate::agent::model::quota_reader)
        .collect()
}

/// One pool of a quota as the section shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownPool {
    pub pool: SectionPool,
    pub windows: Vec<ShownWindow>,
}

/// The limits one profile's agent on one host last reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownLimits {
    /// The host's index in [`UsageModel::hosts`].
    pub host: usize,
    /// The profile, else `No profile`.
    pub profile: String,
    /// The agent's title from the host's rows, else its name, else
    /// `Unknown agent`.
    pub agent: String,
    /// When the agent reported them.
    pub reported_at: EpochSeconds,
    /// Reported more than [`STALE_AFTER`] before now (`agents-quota-status`,
    /// decision 9).
    pub old: bool,
    pub read: LimitsRead,
    /// The profile's last read that failed, beside what was last read.
    pub failed: Option<ShownFailure>,
    /// How the profile's agent is paid for (`agents-billing-plan`,
    /// decision 7): the plan's label as the agent last reported it
    /// (`Claude Max`), or the profile's own `billing`, bounded text.
    pub plan: Option<String>,
}

impl UsageModel {
    pub fn period(&self) -> Period {
        self.period
    }

    /// Changes the period; the caller asks again.
    pub fn set_period(&mut self, period: Period) {
        self.period = period;
    }

    /// The hosts listed, in the order the section shows them.
    pub fn hosts(&self) -> &[HostUsage] {
        &self.hosts
    }

    /// Starts a new ask over `hosts`, each with its first state (`Waiting`
    /// for one asked, `Offline` for one not): the ask's number, which its
    /// answers come back with. Answers to earlier asks are dropped from now.
    pub fn ask(&mut self, hosts: Vec<(Host, HostAnswer)>) -> u64 {
        self.asked += 1;
        self.hosts =
            hosts.into_iter().map(|(host, answer)| HostUsage { name: host.name(), host, answer, fresh: None }).collect();
        self.asked
    }

    /// `host`'s `QUOTA` to ask `asked` (OpenSpec change
    /// `agents-quota-status`, decision 10): its limits replace the ledger's
    /// once the ledger answers too, whichever came first; ignored when a
    /// later ask (or leaving the section) replaced it, or the host isn't
    /// listed. Says whether it changed the model.
    pub fn quota_answer(&mut self, asked: u64, host: &Host, limits: Vec<UsageLimits>) -> bool {
        if asked != self.asked {
            return false;
        }
        let Some(listed) = self.hosts.iter_mut().find(|listed| listed.host == *host) else {
            return false;
        };
        listed.fresh = Some(limits);
        true
    }

    /// The section is left: what it still waits for is dropped, and it
    /// asks anew when shown again.
    pub fn leave(&mut self) {
        self.asked += 1;
        self.hosts.clear();
        self.set_billing.clear();
    }

    /// The `billing` the profiles set, as of the ask just made.
    pub fn set_profile_billing(&mut self, set: Vec<SetBilling>) {
        self.set_billing = set;
    }

    /// The ledger of `host` when its totals are the period's: an answered
    /// one, except a core older than this Brindle asked for last month,
    /// which ignored the month's end and counted from its start to today.
    fn counted<'a>(&self, host: &'a HostUsage) -> Option<&'a UsageLedger> {
        let HostAnswer::Answered(ledger) = &host.answer else { return None };
        (!self.cant_total(ledger)).then_some(ledger)
    }

    fn cant_total(&self, ledger: &UsageLedger) -> bool {
        self.period == Period::LastMonth && ledger.listed.is_none()
    }

    /// Whether host `index` answered but can't give last month's totals
    /// (its core is older than this Brindle): the section says so instead
    /// of showing this month's as last month's (`agents-billing-plan`,
    /// decision 8).
    pub fn cant_total_month(&self, index: usize) -> bool {
        self.hosts.get(index).is_some_and(|host| match &host.answer {
            HostAnswer::Answered(ledger) => self.cant_total(ledger),
            HostAnswer::Waiting | HostAnswer::Offline(_) | HostAnswer::NoLedger | HostAnswer::Failed(_) => false,
        })
    }

    /// The conversations active in the period on each host that gave
    /// totals, newest first as the host listed them, each host's apart.
    pub fn conversations(&self, profiles: &[String]) -> Vec<(usize, ConversationList)> {
        let mut shown = Vec::new();
        for (index, host) in self.hosts.iter().enumerate() {
            let Some(ledger) = self.counted(host) else { continue };
            let list = match &ledger.listed {
                None => ConversationList::Unsupported,
                Some(listed) => ConversationList::Listed {
                    rows: listed
                        .iter()
                        .map(|conversation| ShownConversation {
                            title: conversation
                                .title
                                .as_deref()
                                .map(|title| bounded(title, MAX_TITLE_CHARS))
                                .filter(|title| !title.is_empty())
                                .unwrap_or_else(|| "Untitled".to_string()),
                            profile: profile_label(conversation.profile.as_deref()),
                            no_current_profile: conversation
                                .profile
                                .as_deref()
                                .is_some_and(|name| !profiles.iter().any(|current| current == name)),
                            model: conversation.model.as_deref().unwrap_or("Unknown model").to_string(),
                            last_day: Day(conversation.last_day).date_label(),
                            figures: shown_figures(&conversation.figures),
                        })
                        .collect(),
                    more: ledger.more_conversations,
                },
            };
            shown.push((index, list));
        }
        shown
    }

    /// `host`'s answer to ask `asked`; ignored when a later ask (or leaving
    /// the section) replaced it, or the host isn't listed. Says whether it
    /// changed the model.
    pub fn answer(&mut self, asked: u64, host: &Host, answer: HostAnswer) -> bool {
        if asked != self.asked {
            return false;
        }
        let Some(listed) = self.hosts.iter_mut().find(|listed| listed.host == *host) else {
            return false;
        };
        listed.answer = answer;
        true
    }

    /// The table's rows: per host in the listed order, the answered ones'
    /// rows by profile, agent and model (rows the reply repeats merged),
    /// then the rows it left out, summed. A profile name not among
    /// `profiles` is marked.
    pub fn rows(&self, profiles: &[String]) -> Vec<ShownRow> {
        let mut shown = Vec::new();
        for (index, host) in self.hosts.iter().enumerate() {
            let Some(ledger) = self.counted(host) else { continue };
            let mut grouped: BTreeMap<RowKey<'_>, (Option<&str>, UsageFigures)> = BTreeMap::new();
            for row in &ledger.rows {
                let key = (row.profile.as_deref(), row.agent.as_str(), row.model.as_deref());
                let entry = grouped.entry(key).or_insert((None, UsageFigures::default()));
                entry.0 = entry.0.or(row.title.as_deref());
                add_figures(&mut entry.1, &row.figures);
            }
            for ((profile, agent, model), (title, figures)) in grouped {
                let label = RowLabel::Row {
                    profile: profile_label(profile),
                    no_current_profile: profile.is_some_and(|name| !profiles.iter().any(|current| current == name)),
                    agent: agent_label(agent, title),
                    model: model.unwrap_or("Unknown model").to_string(),
                };
                shown.push(ShownRow { host: index, label, figures: shown_figures(&figures) });
            }
            if let Some(more) = &ledger.more {
                shown.push(ShownRow { host: index, label: RowLabel::More { rows: more.rows }, figures: shown_figures(&more.figures) });
            }
        }
        shown
    }

    /// The sum of the hosts that gave totals, per figure, each currency apart,
    /// the rows a reply left out included; with how many of the listed
    /// hosts it covers.
    pub fn sum(&self) -> ShownSum {
        let mut sum = UsageFigures::default();
        let mut covered = 0;
        for host in &self.hosts {
            let Some(ledger) = self.counted(host) else { continue };
            covered += 1;
            for row in &ledger.rows {
                add_figures(&mut sum, &row.figures);
            }
            if let Some(more) = &ledger.more {
                add_figures(&mut sum, &more.figures);
            }
        }
        ShownSum { figures: shown_figures(&sum), covered, listed: self.hosts.len() }
    }

    /// The limits each profile's agent last reported on each answered host,
    /// as reported, newest first per host as the reply lists them, each
    /// window whose reset is at or before `now` marked expired.
    pub fn limits(&self, now: EpochSeconds) -> Vec<ShownLimits> {
        let mut shown = Vec::new();
        for (index, host) in self.hosts.iter().enumerate() {
            let HostAnswer::Answered(ledger) = &host.answer else { continue };
            let mut plans = self.plan_texts(&host.host, ledger);
            for limits in host.fresh.as_ref().unwrap_or(&ledger.limits) {
                let title = ledger.rows.iter().find(|row| row.agent == limits.agent).and_then(|row| row.title.as_deref());
                let read = read_limits(limits, now);
                shown.push(ShownLimits {
                    plan: PlanText::take(&mut plans, limits.profile.as_deref(), &limits.agent),
                    host: index,
                    profile: profile_label(limits.profile.as_deref()),
                    agent: agent_label(&limits.agent, title),
                    reported_at: EpochSeconds(limits.reported_at),
                    // A failure alone has no read to be old.
                    old: read != LimitsRead::NoRead && now.0.saturating_sub(limits.reported_at) > STALE_AFTER,
                    read,
                    failed: limits
                        .failed
                        .as_ref()
                        .map(|failed| ShownFailure { at: EpochSeconds(failed.at), reason: failed.reason.clone() }),
                });
            }
            // A profile with a plan and no limits shows the plan alone.
            for plan in plans.into_iter().filter(|plan| !plan.used) {
                let title = plan.agent.as_deref().and_then(|agent| {
                    ledger.rows.iter().find(|row| row.agent == agent).and_then(|row| row.title.as_deref())
                });
                shown.push(ShownLimits {
                    host: index,
                    profile: profile_label(plan.profile.as_deref()),
                    // A plan the profile sets names no agent.
                    agent: plan.agent.as_deref().map(|agent| agent_label(agent, title)).unwrap_or_default(),
                    reported_at: EpochSeconds(plan.at.unwrap_or(0)),
                    old: false,
                    read: LimitsRead::NoRead,
                    failed: None,
                    plan: Some(plan.text),
                });
            }
        }
        shown
    }

    /// How each profile's agent on `host` is paid for, as text to show:
    /// the profile's own `billing` when it sets one, else the plan's label
    /// as the agent last reported it (its plan when it sent no label);
    /// none for a plan that is neither. A profile that sets `billing` and
    /// has no plan reported is there too.
    fn plan_texts(&self, host: &Host, ledger: &UsageLedger) -> Vec<PlanText> {
        let set = |profile: &str| self.set_billing.iter().find(|set| set.host == *host && set.profile == profile);
        let mut texts: Vec<PlanText> = ledger
            .plans
            .iter()
            .filter_map(|plan| {
                let text = match plan.profile.as_deref().and_then(set) {
                    Some(set) => set_text(set.billing),
                    None => bounded(plan.label.as_deref().or(plan.plan.as_deref())?, MAX_PLAN_CHARS),
                };
                (!text.is_empty()).then(|| PlanText {
                    profile: plan.profile.clone(),
                    agent: Some(plan.agent.clone()),
                    at: Some(plan.reported_at),
                    text,
                    used: false,
                })
            })
            .collect();
        for set in self.set_billing.iter().filter(|set| set.host == *host) {
            let reported = ledger.plans.iter().any(|plan| plan.profile.as_deref() == Some(set.profile.as_str()));
            if !reported {
                texts.push(PlanText {
                    profile: Some(set.profile.clone()),
                    agent: None,
                    at: None,
                    text: set_text(set.billing),
                    used: false,
                });
            }
        }
        texts
    }
}

/// A profile's plan as text, and whether a limits entry has taken it.
struct PlanText {
    profile: Option<String>,
    /// The agent's name it was reported for; none for the profile's own
    /// setting, which names no agent.
    agent: Option<String>,
    at: Option<u64>,
    text: String,
    used: bool,
}

impl PlanText {
    /// The text of the first plan not taken yet for `profile` and `agent`,
    /// which it marks taken.
    fn take(plans: &mut [Self], profile: Option<&str>, agent: &str) -> Option<String> {
        let plan = plans
            .iter_mut()
            .find(|plan| !plan.used && plan.profile.as_deref() == profile && plan.agent.as_deref().is_none_or(|a| a == agent))?;
        plan.used = true;
        Some(plan.text.clone())
    }
}

/// What a profile's own `billing` reads as in the plans.
fn set_text(billing: ProfileBilling) -> String {
    match billing {
        // A profile that sets nothing has no setting to show.
        ProfileBilling::Auto => String::new(),
        ProfileBilling::Subscription => "Subscription (set in the profile)".to_string(),
        ProfileBilling::Api => "API, billed per use (set in the profile)".to_string(),
    }
}

/// A reply's row as the table groups it: profile, agent and model.
type RowKey<'a> = (Option<&'a str>, &'a str, Option<&'a str>);

/// A reported limits value read by the zone's own parser for its source,
/// given the value in the shape that parser reads: Claude's under
/// `_meta["_claude/rateLimit"]`, Codex's under `codex.rate_limits`.
fn read_limits(limits: &UsageLimits, now: EpochSeconds) -> LimitsRead {
    let unread = || LimitsRead::Unread { source: limits.source.clone() };
    let expired = |window: LimitWindow| ShownWindow { expired: window.resets_at.is_some_and(|reset| reset <= now), window };
    if limits.value.is_null() && limits.failed.is_some() {
        return LimitsRead::NoRead;
    }
    if limits.source == "quota" {
        let Ok(quota) = QuotaSnapshot::from_value(&limits.value) else { return unread() };
        let pools = section_pools(&quota, &limits.agent)
            .into_iter()
            .map(|pool| ShownPool { windows: pool.windows.iter().cloned().map(expired).collect(), pool })
            .collect();
        return LimitsRead::Pools { pools };
    }
    let mut shape = serde_json::Map::new();
    let (parsed, balance) = match limits.source.as_str() {
        "claude" => {
            shape.insert("_meta".into(), serde_json::json!({ "_claude/rateLimit": limits.value }));
            (claude_limits(&shape), None)
        }
        "codex" => {
            shape.insert("codex".into(), serde_json::json!({ "rate_limits": limits.value }));
            let balance = limits.value.get("credits").and_then(|credits| credits.get("balance"));
            (codex_limits(&shape), balance.filter(|balance| balance.is_number()).map(ToString::to_string))
        }
        _ => return unread(),
    };
    let Some(parsed) = parsed else { return unread() };
    let windows = parsed
        .windows
        .into_iter()
        .map(|window| ShownWindow { expired: window.resets_at.is_some_and(|reset| reset <= now), window })
        .collect();
    LimitsRead::Read { windows, balance }
}

fn profile_label(profile: Option<&str>) -> String {
    profile.unwrap_or("No profile").to_string()
}

fn agent_label(agent: &str, title: Option<&str>) -> String {
    match (title, agent) {
        (Some(title), _) if !title.is_empty() => title.to_string(),
        (_, "") => "Unknown agent".to_string(),
        (_, agent) => agent.to_string(),
    }
}

/// `a` plus `b`, absent only when both are.
fn add(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0).saturating_add(b.unwrap_or(0))),
    }
}

/// Adds `more` to `sum`, figure by figure and currency by currency.
fn add_figures(sum: &mut UsageFigures, more: &UsageFigures) {
    sum.input = add(sum.input, more.input);
    sum.output = add(sum.output, more.output);
    sum.cache_read = add(sum.cache_read, more.cache_read);
    sum.cache_write = add(sum.cache_write, more.cache_write);
    sum.thinking = add(sum.thinking, more.thinking);
    sum.requests = add(sum.requests, more.requests);
    sum.turns = add(sum.turns, more.turns);
    sum.credits_nano = add(sum.credits_nano, more.credits_nano);
    sum.premium_milli = add(sum.premium_milli, more.premium_milli);
    // Costs paid for in different ways are never added together: each kind
    // adds to its own (`agents-billing-plan`, decision 3).
    for (sum, more) in [
        (&mut sum.billed, &more.billed),
        (&mut sum.subscription, &more.subscription),
        (&mut sum.cost, &more.cost),
    ] {
        for (currency, amount) in more {
            let total = sum.entry(currency.clone()).or_default();
            *total = total.saturating_add(*amount);
        }
    }
}

/// One amount per currency, never summed across them, joined by `, `;
/// [`ABSENT`] for none.
fn amounts(costs: &BTreeMap<String, u64>) -> String {
    if costs.is_empty() {
        return ABSENT.to_string();
    }
    costs.iter().map(|(currency, nano)| cost_of(currency, *nano)).collect::<Vec<_>>().join(", ")
}

/// All the tokens of `figures`: input, output, cache reads and cache
/// writes, which the ledger keeps apart (its input leaves out what the
/// cache served). Not thinking, which every agent counts in its output.
/// None when none of the four was reported.
fn all_tokens(figures: &UsageFigures) -> Option<u64> {
    [figures.input, figures.output, figures.cache_read, figures.cache_write].into_iter().fold(None, add)
}

/// The figures as the table shows them.
fn shown_figures(figures: &UsageFigures) -> ShownFigures {
    let count = |figure: Option<u64>| figure.map_or_else(|| ABSENT.to_string(), thousands);
    ShownFigures {
        input: ShownTokens::of(figures.input),
        output: ShownTokens::of(figures.output),
        cache_read: ShownTokens::of(figures.cache_read),
        cache_write: ShownTokens::of(figures.cache_write),
        thinking: ShownTokens::of(figures.thinking),
        tokens: ShownTokens::of(all_tokens(figures)),
        requests: count(figures.requests),
        turns: count(figures.turns),
        billed: amounts(&figures.billed),
        list_price: amounts(&figures.subscription),
        cost: amounts(&figures.cost),
        credits: figures.credits_nano.map_or_else(|| ABSENT.to_string(), |nano| spend_label(&Spend::Credits { nano })),
        premium: figures.premium_milli.map_or_else(|| ABSENT.to_string(), thousandths),
    }
}

/// A whole number with thousands separators: `1,234,567`.
fn thousands(count: u64) -> String {
    let digits = count.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// Thousandths as a decimal, trailing zeros dropped: `1,500` reads `1.5`.
fn thousandths(milli: u64) -> String {
    let (whole, part) = (milli / 1_000, milli % 1_000);
    if part == 0 {
        return thousands(whole);
    }
    let part = format!("{part:03}");
    format!("{}.{}", thousands(whole), part.trim_end_matches('0'))
}

/// A whole nano amount in `currency` as the zone's `cost_label` shows it.
fn cost_of(currency: &str, nano: u64) -> String {
    nano_label(currency, nano)
}

/// The hosts an ask lists, with each one's first state: this machine,
/// asked; then each remote endpoint the process knows (`Hosts`), a
/// connected one asked and a connecting or offline one listed with why and
/// not asked, as the section never connects to read a ledger.
pub fn first_answers(remotes: Vec<(Host, HostState)>) -> Vec<(Host, HostAnswer)> {
    let remotes = remotes.into_iter().filter(|(host, _)| !host.is_local()).map(|(host, state)| {
        let answer = match state {
            HostState::Connected => HostAnswer::Waiting,
            HostState::Connecting => HostAnswer::Offline("still connecting".into()),
            HostState::Offline(why) => HostAnswer::Offline(why),
        };
        (host, answer)
    });
    std::iter::once((Host::Local, HostAnswer::Waiting)).chain(remotes).collect()
}

impl HostAnswer {
    /// The answer as the dump names it.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Answered(_) => "answered",
            Self::Offline(_) => "offline",
            Self::NoLedger => "no-ledger",
            Self::Failed(_) => "failed",
        }
    }
}

/// A column of figures in the section's tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Figure {
    Input,
    Output,
    CacheRead,
    CacheWrite,
    Thinking,
    /// All tokens together ([`all_tokens`]).
    Tokens,
    Requests,
    Turns,
    /// Cost billed per use.
    Billed,
    /// A subscription's cost at list prices.
    ListPrice,
    /// Cost of unknown payment.
    Cost,
    Credits,
    Premium,
}

impl Figure {
    /// What a conversation's row may show: its tokens together, and what it
    /// cost.
    pub const LISTED: [Self; 5] = [Self::Tokens, Self::Billed, Self::ListPrice, Self::Cost, Self::Credits];

    /// What a row of the totals, and their sum, may show: each kind of
    /// token apart.
    pub const TOTALS: [Self; 12] = [
        Self::Input,
        Self::Output,
        Self::CacheRead,
        Self::CacheWrite,
        Self::Thinking,
        Self::Requests,
        Self::Turns,
        Self::Billed,
        Self::ListPrice,
        Self::Cost,
        Self::Credits,
        Self::Premium,
    ];

    /// Whether this is one of the three costs, which are never added
    /// together.
    pub fn is_cost(self) -> bool {
        match self {
            Self::Billed | Self::ListPrice | Self::Cost => true,
            Self::Input
            | Self::Output
            | Self::CacheRead
            | Self::CacheWrite
            | Self::Thinking
            | Self::Tokens
            | Self::Requests
            | Self::Turns
            | Self::Credits
            | Self::Premium => false,
        }
    }

    /// The column's head.
    pub fn label(self) -> &'static str {
        match self {
            Self::Input => "Input",
            Self::Output => "Output",
            Self::CacheRead => "Cache read",
            Self::CacheWrite => "Cache write",
            Self::Thinking => "Thinking",
            Self::Tokens => "Tokens",
            Self::Requests => "Requests",
            Self::Turns => "Turns",
            Self::Billed => "Billed",
            Self::ListPrice => "List price",
            Self::Cost => "Unknown payment",
            Self::Credits => "AI credits",
            Self::Premium => "Premium requests",
        }
    }

    /// The dump's name for it.
    fn key(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Output => "output",
            Self::CacheRead => "cache_read",
            Self::CacheWrite => "cache_write",
            Self::Thinking => "thinking",
            Self::Tokens => "tokens",
            Self::Requests => "requests",
            Self::Turns => "turns",
            Self::Billed => "billed",
            Self::ListPrice => "list_price",
            Self::Cost => "unknown_payment",
            Self::Credits => "credits",
            Self::Premium => "premium",
        }
    }

    /// This figure of `figures` as a cell draws it, a token count short.
    pub fn drawn(self, figures: &ShownFigures) -> &str {
        self.tokens_of(figures).map_or_else(|| self.exact(figures), |tokens| &tokens.short)
    }

    /// The token count this figure is, if it is one.
    fn tokens_of(self, figures: &ShownFigures) -> Option<&ShownTokens> {
        match self {
            Self::Input => Some(&figures.input),
            Self::Output => Some(&figures.output),
            Self::CacheRead => Some(&figures.cache_read),
            Self::CacheWrite => Some(&figures.cache_write),
            Self::Thinking => Some(&figures.thinking),
            Self::Tokens => Some(&figures.tokens),
            Self::Requests
            | Self::Turns
            | Self::Billed
            | Self::ListPrice
            | Self::Cost
            | Self::Credits
            | Self::Premium => None,
        }
    }

    /// This figure of `figures` in full, as the cell's name and the dump
    /// say it.
    pub fn exact(self, figures: &ShownFigures) -> &str {
        match self {
            Self::Input => &figures.input.exact,
            Self::Output => &figures.output.exact,
            Self::CacheRead => &figures.cache_read.exact,
            Self::CacheWrite => &figures.cache_write.exact,
            Self::Thinking => &figures.thinking.exact,
            Self::Tokens => &figures.tokens.exact,
            Self::Requests => &figures.requests,
            Self::Turns => &figures.turns,
            Self::Billed => &figures.billed,
            Self::ListPrice => &figures.list_price,
            Self::Cost => &figures.cost,
            Self::Credits => &figures.credits,
            Self::Premium => &figures.premium,
        }
    }
}

/// The columns a table shows: each of `may` ([`Figure::TOTALS`] or
/// [`Figure::LISTED`]) that some of `figures`, its rows, reports, in that
/// order. A figure no agent reported anywhere would be a column of dashes
/// in a dialog too narrow for all of them.
pub fn figure_columns<'a>(may: &[Figure], figures: impl IntoIterator<Item = &'a ShownFigures>) -> Vec<Figure> {
    let figures: Vec<&ShownFigures> = figures.into_iter().collect();
    may.iter().copied().filter(|figure| figures.iter().any(|shown| figure.exact(shown) != ABSENT)).collect()
}

/// What is said under the conversations' table: what its `Tokens` adds up,
/// and what a cost column means that the totals' table, whose columns are
/// `totals`, doesn't show and so doesn't explain. None when neither is
/// there.
pub fn list_note(columns: &[Figure], totals: &[Figure]) -> Option<String> {
    let tokens = columns
        .contains(&Figure::Tokens)
        .then(|| "Tokens are input, output, cache reads and cache writes together; thinking is part of the output.".to_string());
    let unexplained: Vec<Figure> = columns.iter().copied().filter(|figure| !totals.contains(figure)).collect();
    let parts: Vec<String> = tokens.into_iter().chain(cost_note(&unexplained)).collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// What the cost columns among `columns` mean, said under the table
/// (`agents-billing-plan`, decision 10): a subscription's cost is what the
/// use would cost at list prices, billed cost is the agent's own estimate
/// with the provider's invoice the record, and no kind is added to another.
/// None when no cost column shows.
pub fn cost_note(columns: &[Figure]) -> Option<String> {
    let mut parts = Vec::new();
    if columns.contains(&Figure::Billed) {
        parts.push("Billed is the agent's own estimate of what it was charged for; the provider's invoice is the record.");
    }
    if columns.contains(&Figure::ListPrice) {
        parts.push("List price is what a subscription's use would cost at the provider's list prices, not what was billed.");
    }
    if columns.contains(&Figure::Cost) {
        parts.push("Unknown payment is a cost the agent reported without saying how it is paid for.");
    }
    let kinds = columns.iter().filter(|figure| figure.is_cost()).count();
    if kinds > 1 {
        parts.push("The kinds are never added together.");
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// What is said under a host's totals: how many conversations it follows,
/// what the cost columns mean ([`cost_note`]), and, since its rows are per
/// model, which of a turn's models a cost is on (`agents-billing-plan`,
/// decision 11).
pub fn totals_note(conversations: u32, columns: &[Figure]) -> String {
    let followed = format!("{conversations} conversations followed");
    match cost_note(columns) {
        None => followed,
        Some(costs) => format!("{followed}. {costs} A cost covers the whole turn, helper models included, on its main model's row."),
    }
}

/// A report's time: `13:02 UTC` on `now`'s UTC day, else with its date,
/// `2026-12-10 13:02 UTC`. UTC, as the section's days are.
pub fn reported_label(at: EpochSeconds, now: EpochSeconds) -> String {
    let (day, seconds) = (at.0 / SECONDS_PER_DAY, at.0 % SECONDS_PER_DAY);
    let time = format!("{:02}:{:02} UTC", seconds / 3_600, seconds % 3_600 / 60);
    if day == now.0 / SECONDS_PER_DAY {
        return time;
    }
    let (year, month, date) = civil_date(day);
    format!("{year}-{month:02}-{date:02} {time}")
}

/// The proleptic Gregorian date of `days` since 1970-01-01 (Howard
/// Hinnant's `civil_from_days`).
fn civil_date(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let date = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, date)
}

/// The day number of the proleptic Gregorian date `year`-`month`-`date`
/// (Howard Hinnant's `days_from_civil`): days since 1970-01-01, 0 before it.
fn days_from_civil(year: u64, month: u64, date: u64) -> u64 {
    let year = if month <= 2 { year.saturating_sub(1) } else { year };
    let era = year / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + date.saturating_sub(1);
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe).saturating_sub(719_468)
}

/// A reported limit window as the section's item shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowItem {
    /// The window as the zone names it (`5h`, `Week`).
    pub title: String,
    /// Its share and reset at `now`, as reported.
    pub description: String,
    /// The share for its bar (0 to 1, past 1 when over), when the agent
    /// sent one.
    pub share: Option<f32>,
}

/// `window` at `now`: its share as reported and when it resets, or that
/// its reset has passed (the share then is the agent's last, not today's).
pub fn window_item(window: &ShownWindow, now: EpochSeconds) -> WindowItem {
    let used = window.window.used.map(|used| used.percent());
    let share = used.map(|percent| percent as f32 / 100.);
    let reached = matches!(window.window.status, WindowStatus::Rejected);
    let amount = match (reached, used) {
        (true, _) => "limit reached".to_string(),
        (false, Some(percent)) => format!("{percent}%"),
        (false, None) => "no share reported".to_string(),
    };
    let description = match window.window.resets_at {
        _ if window.expired => format!("{amount} when reported · reset passed"),
        Some(reset) => {
            let (count, unit, _) = time_left(reset.0.saturating_sub(now.0));
            format!("{amount} · resets in {count}{unit}")
        }
        None => amount,
    };
    WindowItem { title: window.window.short(), description, share }
}

impl UsageModel {
    /// The section's `--- settings` line: the period, each host's answer,
    /// the rows with the figures they report, in full, the sum's, how many hosts it
    /// covers, the focused control and the error line, then each host's
    /// conversations. A plan's label is the agent's text and stays out of
    /// this output.
    pub fn describe(&self, profiles: &[String], field: &str, error: &Option<String>) -> String {
        let reported = |may: &[Figure], figures: &ShownFigures| -> Vec<String> {
            may.iter()
                .filter(|figure| figure.exact(figures) != ABSENT)
                .map(|figure| format!("{}={}", figure.key(), figure.exact(figures)))
                .collect()
        };
        let hosts: Vec<String> = self.hosts.iter().map(|host| format!("{}={}", host.name, host.answer.word())).collect();
        let rows: Vec<String> = self
            .rows(profiles)
            .iter()
            .map(|row| {
                let label = match &row.label {
                    RowLabel::Row { profile, no_current_profile, agent, model } => {
                        let mark = if *no_current_profile { " (no current profile)" } else { "" };
                        format!("{profile}{mark} {agent} {model}")
                    }
                    RowLabel::More { rows } => format!("{rows} more"),
                };
                format!("{} {label} {}", self.hosts[row.host].name, reported(&Figure::TOTALS, &row.figures).join(" "))
            })
            .collect();
        let sum = self.sum();
        let mut conversations: Vec<String> = Vec::new();
        for (index, host) in self.hosts.iter().enumerate() {
            if self.cant_total_month(index) {
                conversations.push(format!("{} no-month-totals", host.name));
            }
        }
        for (index, list) in self.conversations(profiles) {
            let host = &self.hosts[index].name;
            match list {
                ConversationList::Unsupported => conversations.push(format!("{host} unsupported")),
                ConversationList::Listed { rows, more } => {
                    for row in rows {
                        let mark = if row.no_current_profile { " (no current profile)" } else { "" };
                        conversations.push(format!(
                            "{host} {} / {}{mark} / {} / {} {}",
                            row.title,
                            row.profile,
                            row.model,
                            row.last_day,
                            reported(&Figure::LISTED, &row.figures).join(" ")
                        ));
                    }
                    if more > 0 {
                        conversations.push(format!("{host} {more} more"));
                    }
                }
            }
        }
        format!(
            "--- settings section=Usage mode=form period={:?} hosts={hosts:?} rows={rows:?} sum=[{}] covered={}/{} field={field:?} error={error:?} conversations={conversations:?}\n",
            self.period.label(),
            reported(&Figure::TOTALS, &sum.figures).join(" "),
            sum.covered,
            sum.listed,
        )
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::client::{UsageMore, UsageRow};
    use serde_json::json;

    use super::*;
    use crate::config::RemoteTarget;
    use crate::agent::model::WindowStatus;

    fn ssh(host: &str) -> Host {
        Host::named(
            host,
            RemoteTarget::Ssh { host: host.into(), user: None, port: None, identity_file: None, ssh_args: Vec::new() },
        )
    }

    fn row(profile: Option<&str>, agent: &str, model: Option<&str>, figures: UsageFigures) -> UsageRow {
        UsageRow { profile: profile.map(Into::into), agent: agent.into(), title: None, model: model.map(Into::into), figures }
    }

    fn output(tokens: u64) -> UsageFigures {
        UsageFigures { output: Some(tokens), ..UsageFigures::default() }
    }

    fn ledger(rows: Vec<UsageRow>) -> UsageLedger {
        UsageLedger { rows, ..UsageLedger::default() }
    }

    fn profiles(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    /// 2026-12-13, 15:00 UTC.
    const NOW: EpochSeconds = EpochSeconds(1_797_174_000);

    #[test]
    fn each_period_is_the_utc_days_ending_today() {
        let today = Day::of(NOW);
        assert_eq!(today, Day(20_800));
        assert_eq!(Day::of(EpochSeconds(20_800 * 86_400)), today, "UTC midnight starts the day");
        assert_eq!(Day::of(EpochSeconds(20_800 * 86_400 - 1)), Day(20_799), "a second before is the day before");
        let since = |period: Period, today| period.span(today).since;
        assert_eq!(since(Period::Days7, today), Some(Day(20_794)));
        assert_eq!(since(Period::Days30, today), Some(Day(20_771)));
        assert_eq!(since(Period::Days90, today), Some(Day(20_711)));
        assert_eq!(Period::AllTime.span(today), Span { since: None, until: None });
        assert_eq!(since(Period::Days90, Day(3)), Some(Day(0)), "never before the epoch");
        assert_eq!(Period::Days7.span(today).until, None, "the last days end today");
        assert_eq!(Period::default(), Period::Days7, "7 days when first shown");
        assert_eq!(
            Period::ALL.map(Period::label),
            ["This month", "Last month", "7 days", "30 days", "90 days", "All time"]
        );
    }

    /// `agents-billing-plan` decision 4, the spec's "Last month": a month is
    /// its UTC calendar month, this one to today, the last one whole, over a
    /// year's end, and in a leap year's February.
    #[test]
    fn the_months_are_utc_calendar_months() {
        let date = |year, month, date| Day::from_civil(year, month, date);
        let span = |period: Period, today: Day| {
            let span = period.span(today);
            (span.since.map(Day::date_label), span.until.map(Day::date_label))
        };
        let on = |text: &str| Some(text.to_string());
        let today = date(2026, 12, 18);
        assert_eq!(span(Period::ThisMonth, today), (on("2026-12-01"), None), "this month runs to today");
        assert_eq!(span(Period::LastMonth, today), (on("2026-11-01"), on("2026-11-30")));
        assert_eq!(span(Period::LastMonth, date(2026, 12, 1)), (on("2026-11-01"), on("2026-11-30")), "the first day");
        assert_eq!(span(Period::ThisMonth, date(2026, 12, 31)), (on("2026-12-01"), None));
        assert_eq!(span(Period::LastMonth, date(2027, 1, 9)), (on("2026-12-01"), on("2026-12-31")), "over a year's end");
        assert_eq!(span(Period::LastMonth, date(2028, 3, 5)), (on("2028-02-01"), on("2028-02-29")), "a leap February");
        assert_eq!(span(Period::LastMonth, date(2026, 3, 5)), (on("2026-02-01"), on("2026-02-28")));
        assert_eq!(date(1970, 1, 1), Day(0));
        assert_eq!(date(2026, 12, 13), Day::of(NOW));
        assert_eq!(Day::of(NOW).civil(), (2026, 12, 13));
    }

    #[test]
    fn rows_are_grouped_per_host_by_profile_agent_and_model() {
        let mut model = UsageModel::default();
        let asked = model.ask(vec![(Host::Local, HostAnswer::Waiting), (ssh("A8"), HostAnswer::Waiting)]);
        let mut titled = row(Some("Claude"), "@agentclientprotocol/claude-agent-acp", Some("opus"), output(10));
        titled.title = Some("Claude Code".into());
        let local = UsageLedger {
            rows: vec![
                row(Some("Work"), "codex-acp", None, output(5)),
                titled,
                row(Some("Claude"), "@agentclientprotocol/claude-agent-acp", Some("opus"), output(1)),
                row(None, "", Some("m"), output(2)),
            ],
            more: Some(Box::new(UsageMore { rows: 3, figures: output(7) })),
            ..UsageLedger::default()
        };
        assert!(model.answer(asked, &Host::Local, HostAnswer::Answered(local)));
        assert!(model.answer(asked, &ssh("A8"), HostAnswer::of(Ok(ledger(vec![row(Some("Codex"), "codex-acp", Some("gpt"), output(3))])))));

        let rows = model.rows(&profiles(&["Claude", "Work", "Codex"]));
        let labels: Vec<(usize, RowLabel, String)> = rows.iter().map(|row| (row.host, row.label.clone(), row.figures.output.exact.clone())).collect();
        let label = |profile: &str, agent: &str, model: &str| RowLabel::Row {
            profile: profile.into(),
            no_current_profile: false,
            agent: agent.into(),
            model: model.into(),
        };
        assert_eq!(
            labels,
            [
                (0, label("No profile", "Unknown agent", "m"), "2".to_string()),
                (0, label("Claude", "Claude Code", "opus"), "11".to_string()),
                (0, label("Work", "codex-acp", "Unknown model"), "5".to_string()),
                (0, RowLabel::More { rows: 3 }, "7".to_string()),
                (1, label("Codex", "codex-acp", "gpt"), "3".to_string()),
            ]
        );
        assert_eq!(model.hosts()[1].name, "A8");
    }

    #[test]
    fn the_sum_covers_the_hosts_that_answered_and_keeps_currencies_apart() {
        let mut model = UsageModel::default();
        let asked = model.ask(vec![
            (Host::Local, HostAnswer::Waiting),
            (ssh("A8"), HostAnswer::Waiting),
            (ssh("down"), HostAnswer::Offline("ssh: connect to host down: refused".into())),
            (ssh("old"), HostAnswer::Waiting),
        ]);
        let usd = |nano: u64| UsageFigures { cost: BTreeMap::from([("USD".to_string(), nano)]), ..output(1000) };
        let mut eur = usd(1_250_000_000);
        eur.cost.insert("EUR".into(), 500_000_000);
        eur.output = Some(500);
        model.answer(asked, &Host::Local, HostAnswer::Answered(ledger(vec![row(Some("Claude"), "claude", None, usd(200_000_000))])));
        model.answer(asked, &ssh("A8"), HostAnswer::Answered(ledger(vec![row(Some("Codex"), "codex", None, eur)])));
        model.answer(asked, &ssh("old"), HostAnswer::of(Err(UsageError::NotOffered)));
        assert_eq!(model.hosts()[3].answer, HostAnswer::NoLedger, "an older server keeps no ledger");

        let sum = model.sum();
        assert_eq!((sum.covered, sum.listed), (2, 4), "the offline host and the one without a ledger don't count");
        assert_eq!(sum.figures.output, ShownTokens { short: "1.5k".into(), exact: "1,500".into() });
        assert_eq!(sum.figures.cost, "0.50 EUR, $1.45", "each currency apart, never summed across");
        assert_eq!(sum.figures.input.short, ABSENT, "no host reported it");

        let empty = UsageModel::default().sum();
        assert_eq!((empty.covered, empty.listed, empty.figures.output.exact.as_str()), (0, 0, ABSENT));
    }

    #[test]
    fn an_absent_figure_shows_a_dash_and_a_reported_zero_shows_zero() {
        let figures = UsageFigures {
            input: Some(1_234_567),
            turns: Some(0),
            credits_nano: Some(1_250_000_000),
            premium_milli: Some(1_500),
            cost: BTreeMap::from([("USD".to_string(), 1_000_000)]),
            ..UsageFigures::default()
        };
        let shown = shown_figures(&figures);
        assert_eq!(shown.input, ShownTokens { short: "1.2M".into(), exact: "1,234,567".into() });
        assert_eq!(shown.turns, "0", "a reported 0 is 0");
        let absent = ShownTokens { short: ABSENT.into(), exact: ABSENT.into() };
        assert_eq!((&shown.output, &shown.cache_read), (&absent, &absent));
        assert_eq!(shown.credits, "1.25 AI credits");
        assert_eq!(shown.premium, "1.5");
        assert_eq!(shown.cost, "<$0.01");
        assert_eq!(shown_figures(&UsageFigures::default()).cost, ABSENT);
        assert_eq!((thousands(0), thousands(999), thousands(1_000), thousands(12_345)), ("0".into(), "999".into(), "1,000".into(), "12,345".into()));
        assert_eq!((thousandths(2_000), thousandths(1_234), thousandths(1_000_010)), ("2".into(), "1.234".into(), "1,000.01".into()));
    }

    #[test]
    fn a_name_no_current_profile_has_is_marked() {
        let mut model = UsageModel::default();
        let asked = model.ask(vec![(Host::Local, HostAnswer::Waiting)]);
        let rows = vec![row(Some("Work"), "claude", None, output(1)), row(Some("Claude"), "claude", None, output(1)), row(None, "claude", None, output(1))];
        model.answer(asked, &Host::Local, HostAnswer::Answered(ledger(rows)));
        let marks: Vec<(String, bool)> = model
            .rows(&profiles(&["Claude"]))
            .into_iter()
            .filter_map(|row| match row.label {
                RowLabel::Row { profile, no_current_profile, .. } => Some((profile, no_current_profile)),
                RowLabel::More { .. } => None,
            })
            .collect();
        assert_eq!(
            marks,
            [("No profile".to_string(), false), ("Claude".to_string(), false), ("Work".to_string(), true)],
            "a session started without a profile names none"
        );
    }

    #[test]
    fn a_late_answer_is_dropped() {
        let mut model = UsageModel::default();
        let first = model.ask(vec![(Host::Local, HostAnswer::Waiting), (ssh("A8"), HostAnswer::Waiting)]);
        model.set_period(Period::Days30);
        let second = model.ask(vec![(Host::Local, HostAnswer::Waiting), (ssh("A8"), HostAnswer::Waiting)]);
        assert!(!model.answer(first, &Host::Local, HostAnswer::Answered(ledger(vec![row(None, "a", None, output(1))]))), "the period changed");
        assert_eq!(model.hosts()[0].answer, HostAnswer::Waiting);
        assert!(model.answer(second, &Host::Local, HostAnswer::of(Err(UsageError::Failed("no answer in 5 s".into())))));
        assert_eq!(model.hosts()[0].answer, HostAnswer::Failed("no answer in 5 s".into()));
        assert!(!model.answer(second, &ssh("elsewhere"), HostAnswer::NoLedger), "a host not listed");

        model.leave();
        assert!(!model.answer(second, &ssh("A8"), HostAnswer::NoLedger), "the section was left");
        assert!(model.hosts().is_empty());
        assert_eq!(model.period(), Period::Days30, "the period is kept");
    }

    #[test]
    fn limits_are_shown_as_reported_with_an_expired_window_marked() {
        let (past, ahead) = (NOW.0 - 60, NOW.0 + 3 * 3_600);
        let claude = json!({
            "status": "allowed", "rateLimitType": "five_hour", "utilization": 0.42, "resetsAt": ahead,
            "unifiedWindows": {
                "five_hour": {"utilization": 0.42, "resetsAt": ahead, "status": "allowed"},
                "seven_day": {"utilization": 0.81, "resetsAt": past, "status": "allowed_warning"},
            },
        });
        let codex = json!({
            "primary": {"used_percent": 100.0, "window_minutes": 300, "resets_at": ahead},
            "credits": {"has_credits": true, "unlimited": false, "balance": 12.5},
        });
        let mut titled = row(Some("Claude"), "claude-acp", None, output(1));
        titled.title = Some("Claude Code".into());
        let reported = |profile: &str, agent: &str, source: &str, value: serde_json::Value| UsageLimits {
            profile: Some(profile.into()),
            agent: agent.into(),
            source: source.into(),
            reported_at: NOW.0 - 7_200,
            value,
            failed: None,
        };
        let answered = UsageLedger {
            rows: vec![titled],
            limits: vec![
                reported("Claude", "claude-acp", "claude", claude),
                reported("Codex", "codex-acp", "codex", codex),
                reported("New", "next-acp", "next", json!({"share": 1})),
                reported("Odd", "claude-acp", "claude", json!("not an object")),
            ],
            ..UsageLedger::default()
        };
        let mut model = UsageModel::default();
        let asked = model.ask(vec![(Host::Local, HostAnswer::Waiting), (ssh("A8"), HostAnswer::Waiting)]);
        model.answer(asked, &Host::Local, HostAnswer::Answered(answered));

        let limits = model.limits(NOW);
        assert_eq!(limits.len(), 4, "only the host that answered");
        assert_eq!((limits[0].profile.as_str(), limits[0].agent.as_str()), ("Claude", "Claude Code"));
        assert_eq!(limits[0].reported_at, EpochSeconds(NOW.0 - 7_200), "with the time of the report");
        let LimitsRead::Read { windows, balance } = &limits[0].read else { panic!("{:?}", limits[0].read) };
        let read: Vec<(&str, Option<u64>, bool)> =
            windows.iter().map(|shown| (shown.window.name.0.as_str(), shown.window.used.map(|used| used.percent()), shown.expired)).collect();
        assert_eq!(read, [("five_hour", Some(42), false), ("seven_day", Some(81), true)], "as reported, the past reset marked");
        assert_eq!(windows[1].window.status, WindowStatus::Warning);
        assert_eq!(*balance, None);

        let LimitsRead::Read { windows, balance } = &limits[1].read else { panic!("{:?}", limits[1].read) };
        assert_eq!((windows.len(), windows[0].window.status.clone(), windows[0].expired), (1, WindowStatus::Rejected, false));
        assert_eq!(balance.as_deref(), Some("12.5"), "Codex's balance when it is a number");
        assert_eq!(limits[1].agent, "codex-acp");

        assert_eq!(limits[2].read, LimitsRead::Unread { source: "next".into() }, "a source this build doesn't know");
        assert_eq!(limits[3].read, LimitsRead::Unread { source: "claude".into() });

        // Each window as its item reads: the share and the reset ahead, a
        // passed reset said, a reached limit said.
        let LimitsRead::Read { windows, .. } = &limits[0].read else { panic!() };
        let items: Vec<WindowItem> = windows.iter().map(|window| window_item(window, NOW)).collect();
        assert_eq!(items[0], WindowItem { title: "5h".into(), description: "42% · resets in 3h".into(), share: Some(0.42) });
        assert_eq!(items[1].description, "81% when reported · reset passed");
        let LimitsRead::Read { windows, .. } = &limits[1].read else { panic!() };
        assert_eq!(window_item(&windows[0], NOW).description, "limit reached · resets in 3h");
    }

    /// A quota report in the ledger's form: the transcript's snapshot.
    fn quota_report(agent: &str, reported_at: u64, five: u32) -> UsageLimits {
        UsageLimits {
            profile: Some("Claude".into()),
            agent: agent.into(),
            source: "quota".into(),
            reported_at,
            value: json!({"source": "acp", "observed_at": reported_at, "pools": [
                {"id": "plan", "label": "Plan usage", "state": "available", "meters": [
                    {"id": "five_hour", "window": "PT5H", "share": five, "resets_at": NOW.0 + 3_600},
                    {"id": "seven_day", "window": "P7D", "share": 30, "resets_at": NOW.0 - 60}]},
                {"id": "seven_day_fable", "label": "Fable weekly", "state": "available", "meters": [
                    {"id": "seven_day", "window": "P7D", "share": 120, "resets_at": NOW.0 + 86_400}]},
                {"id": "extra_usage", "label": "Extra usage", "description": "Disabled by your organization",
                 "state": "unavailable"},
            ]}),
            failed: None,
        }
    }

    /// `agents-quota-status`, the spec's "Every pool" and "An old report":
    /// every pool and window of the agent's quota, a model's pool by its
    /// label whatever the model, a pool without windows by its state and
    /// description; a report past six hours marked old, a newer one not.
    #[test]
    fn a_quota_shows_every_pool_and_an_old_report_is_marked() {
        const CLAUDE: &str = "@agentclientprotocol/claude-agent-acp";
        let answered = UsageLedger {
            limits: vec![quota_report(CLAUDE, NOW.0 - 600, 100), quota_report(CLAUDE, NOW.0 - 7 * 3_600, 100)],
            ..UsageLedger::default()
        };
        let mut model = UsageModel::default();
        let asked = model.ask(vec![(Host::Local, HostAnswer::Waiting)]);
        model.answer(asked, &Host::Local, HostAnswer::Answered(answered));
        let limits = model.limits(NOW);
        assert_eq!(limits.iter().map(|shown| shown.old).collect::<Vec<_>>(), [false, true]);
        let LimitsRead::Pools { pools } = &limits[0].read else { panic!("{:?}", limits[0].read) };
        let read: Vec<(&str, Vec<(String, bool)>)> = pools
            .iter()
            .map(|shown| {
                let items = shown.windows.iter().map(|window| (window_item(window, NOW).title, window.expired)).collect();
                (shown.pool.name.as_str(), items)
            })
            .collect();
        assert_eq!(
            read,
            [
                ("Plan usage", vec![("5h".to_string(), false), ("Week".to_string(), true)]),
                ("Fable weekly", vec![("Fable weekly".to_string(), false)]),
                ("Extra usage", Vec::new()),
            ]
        );
        assert_eq!(window_item(&pools[0].windows[0], NOW).description, "10% · resets in 1h");
        assert_eq!(
            (pools[2].pool.state.as_deref(), pools[2].pool.description.as_deref()),
            (Some("unavailable"), Some("Disabled by your organization"))
        );
        let broken = UsageLimits { value: json!("not a snapshot"), ..quota_report(CLAUDE, NOW.0, 1) };
        assert_eq!(read_limits(&broken, NOW), LimitsRead::Unread { source: "quota".into() });
    }

    /// `agents-usage-antigravity` decision 5, the spec's "A failed read": a
    /// failure beside the last kept read shows with it, the read still
    /// shown; one with no read kept shows alone, never marked old.
    #[test]
    fn a_failed_read_shows_beside_the_last_read_or_alone() {
        use brindle_remote_protocol::client::LimitsFailure;
        let failure = LimitsFailure { at: NOW.0 - 30, reason: "retrieving quota summary: offline".into() };
        let kept = UsageLimits {
            profile: Some("Antigravity".into()),
            failed: Some(failure.clone()),
            ..quota_report("Antigravity ACP Server", NOW.0 - 8 * 3_600, 100)
        };
        let alone = UsageLimits {
            profile: Some("Antigravity work".into()),
            agent: "agy".into(),
            source: "quota".into(),
            reported_at: failure.at,
            value: serde_json::Value::Null,
            failed: Some(failure.clone()),
        };
        let answered = UsageLedger { limits: vec![kept, alone], ..UsageLedger::default() };
        let mut model = UsageModel::default();
        let asked = model.ask(vec![(Host::Local, HostAnswer::Waiting)]);
        model.answer(asked, &Host::Local, HostAnswer::Answered(answered));
        let limits = model.limits(NOW);
        let shown = ShownFailure { at: EpochSeconds(failure.at), reason: failure.reason.clone() };
        assert!(matches!(limits[0].read, LimitsRead::Pools { .. }), "the last read stays: {:?}", limits[0].read);
        assert_eq!((limits[0].failed.as_ref(), limits[0].old), (Some(&shown), true));
        assert_eq!((&limits[1].read, limits[1].failed.as_ref(), limits[1].old), (&LimitsRead::NoRead, Some(&shown), false));
        assert_eq!(limits[1].profile, "Antigravity work");
    }

    /// `agents-usage-antigravity` decision 4: the section names each
    /// Antigravity agent profile targeting the host, with its program and
    /// `env`; not another agent's, a terminal's, or another host's.
    #[test]
    fn the_readers_are_the_hosts_antigravity_profiles() {
        let config = crate::config::Config::parse(
            "[remotes.a8]\ntype = \"ssh\"\nhost = \"a8\"\n\n\
             [[profiles]]\nname = \"Antigravity\"\ntype = \"agent\"\ncommand = \"agy\"\nargs = [\"acp\"]\nenv = { AGY_HOME = \"/w\" }\n\n\
             [[profiles]]\nname = \"Antigravity on A8\"\ntype = \"agent\"\ncommand = \"/opt/bin/agy\"\nremote = \"a8\"\n\n\
             [[profiles]]\nname = \"Claude\"\ntype = \"agent\"\ncommand = \"claude-agent-acp\"\n\n\
             [[profiles]]\nname = \"Shell\"\ncommand = \"agy\"\n",
        )
        .unwrap()
        .config;
        let local = quota_readers(&config, &Host::Local);
        assert_eq!(
            local,
            [QuotaReader {
                profile: "Antigravity".into(),
                program: "agy".into(),
                env: BTreeMap::from([("AGY_HOME".to_string(), "/w".to_string())]),
            }]
        );
        let a8 = Host::of(&config, &config.profiles[1]).unwrap();
        let remote = quota_readers(&config, &a8);
        assert_eq!(remote.iter().map(|reader| reader.profile.as_str()).collect::<Vec<_>>(), ["Antigravity on A8"]);
    }

    /// `agents-quota-status` decision 10, the spec's "A fresh read" and
    /// "Leaving before the answer": a host's `QUOTA` replaces its ledger's
    /// limits; one for an earlier ask, a section left, or a host not
    /// listed changes nothing.
    #[test]
    fn a_fresh_quota_replaces_the_ledgers_limits_and_a_late_one_is_ignored() {
        let agent = "codex-acp";
        let mut model = UsageModel::default();
        let first = model.ask(vec![(Host::Local, HostAnswer::Waiting)]);
        let ledger = UsageLedger { limits: vec![quota_report(agent, NOW.0 - 600, 160)], ..UsageLedger::default() };
        model.answer(first, &Host::Local, HostAnswer::Answered(ledger.clone()));
        let five = |model: &UsageModel| {
            let limits = model.limits(NOW);
            let LimitsRead::Pools { pools } = &limits[0].read else { panic!("{:?}", limits[0].read) };
            (limits[0].reported_at, pools[0].windows[0].window.used.map(|used| used.percent()))
        };
        assert_eq!(five(&model), (EpochSeconds(NOW.0 - 600), Some(16)), "the ledger's at first");
        assert!(!model.quota_answer(first, &ssh("A8"), vec![quota_report(agent, NOW.0, 990)]), "a host not listed");
        assert!(model.quota_answer(first, &Host::Local, vec![quota_report(agent, NOW.0, 170)]));
        assert_eq!(five(&model), (NOW, Some(17)), "then the fresh one, with its time");

        let second = model.ask(vec![(Host::Local, HostAnswer::Waiting)]);
        assert!(!model.quota_answer(first, &Host::Local, vec![quota_report(agent, NOW.0, 990)]), "an earlier ask's");
        model.answer(second, &Host::Local, HostAnswer::Answered(ledger));
        assert_eq!(five(&model), (EpochSeconds(NOW.0 - 600), Some(16)), "a new ask starts from the ledger");
        model.leave();
        assert!(!model.quota_answer(second, &Host::Local, vec![quota_report(agent, NOW.0, 990)]), "the section was left");
        assert!(model.limits(NOW).is_empty());
    }

    /// The spec's "Limits as reported": the time a report was made, in
    /// UTC, with its date when it isn't today's.
    #[test]
    fn a_report_reads_its_time_and_its_date_when_not_today() {
        assert_eq!(reported_label(EpochSeconds(NOW.0 - 2 * 3_600 + 120), NOW), "13:02 UTC");
        assert_eq!(reported_label(EpochSeconds(NOW.0 - 3 * 86_400), NOW), "2026-12-10 15:00 UTC");
        assert_eq!(reported_label(EpochSeconds(0), NOW), "1970-01-01 00:00 UTC");
        assert_eq!(reported_label(EpochSeconds(951_782_400), NOW), "2000-02-29 00:00 UTC", "a leap day");
    }

    /// This machine first and asked; a connected endpoint asked, a
    /// connecting or offline one listed and not asked (spec "An offline
    /// host"); this machine never twice.
    #[test]
    fn this_machine_and_connected_hosts_are_asked_the_rest_listed() {
        let first = first_answers(vec![
            (ssh("up"), HostState::Connected),
            (ssh("down"), HostState::Offline("ssh: no route".into())),
            (ssh("new"), HostState::Connecting),
            (Host::Local, HostState::Connected),
        ]);
        assert_eq!(first, [
            (Host::Local, HostAnswer::Waiting),
            (ssh("up"), HostAnswer::Waiting),
            (ssh("down"), HostAnswer::Offline("ssh: no route".into())),
            (ssh("new"), HostAnswer::Offline("still connecting".into())),
        ]);
        assert_eq!(first_answers(Vec::new()), [(Host::Local, HostAnswer::Waiting)]);
    }

    /// The tables show the figures something reported, in order.
    #[test]
    fn only_reported_figures_are_columns() {
        let mut model = UsageModel::default();
        let asked = model.ask(vec![(Host::Local, HostAnswer::Waiting)]);
        let figures = UsageFigures { input: Some(5), turns: Some(1), ..output(3) };
        model.answer(asked, &Host::Local, HostAnswer::Answered(ledger(vec![row(Some("A"), "a", None, figures)])));
        let rows = model.rows(&[]);
        let sum = model.sum();
        let columns = figure_columns(&Figure::TOTALS, rows.iter().map(|row| &row.figures).chain([&sum.figures]));
        assert_eq!(columns, [Figure::Input, Figure::Output, Figure::Turns]);
        assert_eq!(columns.iter().map(|figure| figure.drawn(&sum.figures)).collect::<Vec<_>>(), ["5", "3", "1"]);
        assert!(figure_columns(&Figure::TOTALS, []).is_empty());
        assert_eq!(Figure::TOTALS.map(Figure::label)[11], "Premium requests");
        assert_eq!(Figure::TOTALS.map(Figure::label)[7..10], ["Billed", "List price", "Unknown payment"]);
    }

    fn money(nano: u64) -> BTreeMap<String, u64> {
        BTreeMap::from([("USD".to_string(), nano)])
    }

    /// The spec's "Both kinds": billed, list-price and unknown costs sit in
    /// their own columns in the rows and the sum, never added together,
    /// and the section says what each means.
    #[test]
    fn costs_paid_for_in_different_ways_are_never_added() {
        let mut model = UsageModel::default();
        let asked = model.ask(vec![(Host::Local, HostAnswer::Waiting), (ssh("A8"), HostAnswer::Waiting)]);
        let billed = UsageFigures { billed: money(420_000_000), ..output(10) };
        let list = UsageFigures { subscription: money(1_100_000_000), ..output(20) };
        let unknown = UsageFigures { cost: money(50_000_000), ..output(5) };
        model.answer(
            asked,
            &Host::Local,
            HostAnswer::Answered(ledger(vec![
                row(Some("Claude API"), "claude", None, billed.clone()),
                row(Some("Claude"), "claude", None, list),
                row(Some("Copilot"), "copilot", None, unknown),
            ])),
        );
        let other = UsageFigures { billed: money(80_000_000), subscription: money(10_000_000), ..output(1) };
        model.answer(asked, &ssh("A8"), HostAnswer::Answered(ledger(vec![row(Some("Claude API"), "claude", None, other)])));

        let rows = model.rows(&[]);
        let cells = |row: &ShownRow| (row.figures.billed.clone(), row.figures.list_price.clone(), row.figures.cost.clone());
        let none = || ABSENT.to_string();
        assert_eq!(cells(&rows[1]), ("$0.42".to_string(), none(), none()), "Claude API's cost is billed");
        assert_eq!(cells(&rows[0]), (none(), "$1.10".to_string(), none()), "Claude's is list price");
        assert_eq!(cells(&rows[2]), (none(), none(), "$0.05".to_string()), "Copilot's is of unknown payment");
        let sum = model.sum();
        assert_eq!(
            (sum.figures.billed.as_str(), sum.figures.list_price.as_str(), sum.figures.cost.as_str()),
            ("$0.50", "$1.11", "$0.05"),
            "each kind adds to its own; never 1.52 or 1.66"
        );
        let columns = figure_columns(&Figure::TOTALS, rows.iter().map(|row| &row.figures).chain([&sum.figures]));
        assert_eq!(columns, [Figure::Output, Figure::Billed, Figure::ListPrice, Figure::Cost]);
        let note = cost_note(&columns).unwrap();
        assert!(note.contains("List price is what a subscription's use would cost at the provider's list prices"), "{note}");
        assert!(note.contains("Billed is the agent's own estimate") && note.contains("invoice is the record"), "{note}");
        assert!(note.contains("never added together"), "{note}");
        assert_eq!(cost_note(&[Figure::Output]), None, "no cost column, no note");
        assert!(cost_note(&[Figure::Billed]).is_some_and(|note| !note.contains("never added")), "one kind alone");
    }

    /// The spec's "Last month": the ask for a past month ends on its last
    /// day, which a core older than this change ignores, so its answer (no
    /// `listed`) is not last month's and counts for nothing; the same core
    /// answers "This month" truly, its cost of unknown payment, and the
    /// section says it can't list conversations.
    #[test]
    fn an_older_core_cant_total_last_month_or_list_conversations() {
        let mut model = UsageModel::default();
        let old = || HostAnswer::Answered(ledger(vec![row(Some("Claude"), "claude", None, UsageFigures { cost: money(10_000_000), ..output(3) })]));
        let asked = model.ask(vec![(Host::Local, HostAnswer::Waiting), (ssh("A8"), HostAnswer::Waiting)]);
        model.answer(asked, &Host::Local, old());
        let new = UsageLedger { listed: Some(Vec::new()), ..ledger(vec![row(Some("Claude"), "claude", None, output(7))]) };
        model.answer(asked, &ssh("A8"), HostAnswer::Answered(new));

        assert_eq!(model.sum().figures.output.exact, "10", "a period of days: both count");
        let lists = model.conversations(&[]);
        assert_eq!(lists[0], (0, ConversationList::Unsupported), "the older core can't list conversations");
        assert_eq!(lists[1], (1, ConversationList::Listed { rows: Vec::new(), more: 0 }));
        assert_eq!(model.rows(&[])[0].figures.cost, "$0.01", "its cost is of unknown payment");

        model.set_period(Period::LastMonth);
        assert!(model.cant_total_month(0) && !model.cant_total_month(1));
        let sum = model.sum();
        assert_eq!((sum.figures.output.exact.as_str(), sum.covered, sum.listed), ("7", 1, 2), "only the host that can");
        assert!(model.rows(&[]).iter().all(|row| row.host == 1), "the older core's rows aren't last month's");
        assert_eq!(model.conversations(&[]).iter().map(|(host, _)| *host).collect::<Vec<_>>(), [1]);
        assert!(!model.cant_total_month(9), "a host not listed");
    }

    fn conversation(session: &str, title: Option<&str>, last_day: u32, figures: UsageFigures) -> brindle_remote_protocol::client::UsageConversation {
        brindle_remote_protocol::client::UsageConversation {
            agent: "claude".into(),
            title: title.map(Into::into),
            session: session.into(),
            profile: Some("Claude".into()),
            model: Some("opus".into()),
            first_day: last_day - 2,
            last_day,
            figures,
        }
    }

    /// The spec's "A conversation's row" and the list's bounds: newest first
    /// as the host listed them, its whole totals in the same cost columns,
    /// the profile named when no longer current, a missing or long title
    /// handled, and how many more there were.
    #[test]
    fn the_periods_conversations_are_listed_with_their_totals() {
        let today = Day::of(NOW);
        let mut model = UsageModel::default();
        let asked = model.ask(vec![(Host::Local, HostAnswer::Waiting)]);
        let mut gone = conversation("s3", Some("a\nb"), today.0 - 1, UsageFigures { subscription: money(100_000_000), ..output(5) });
        gone.profile = Some("Old".into());
        gone.model = None;
        let listed = vec![
            conversation("s1", Some("Fix the parser"), today.0, UsageFigures { billed: money(420_000_000), ..output(900) }),
            conversation("s2", None, today.0, UsageFigures::default()),
            gone,
            conversation("s4", Some(&"x".repeat(300)), today.0 - 2, UsageFigures::default()),
        ];
        let answered = UsageLedger { listed: Some(listed), more_conversations: 10, ..ledger(vec![]) };
        model.answer(asked, &Host::Local, HostAnswer::Answered(answered));
        let lists = model.conversations(&profiles(&["Claude"]));
        let (0, ConversationList::Listed { rows, more }) = &lists[0] else { panic!("{lists:?}") };
        assert_eq!(*more, 10);
        assert_eq!(
            (rows[0].title.as_str(), rows[0].profile.as_str(), rows[0].model.as_str(), rows[0].last_day.as_str()),
            ("Fix the parser", "Claude", "opus", "2026-12-13")
        );
        assert_eq!((rows[0].figures.billed.as_str(), rows[0].figures.list_price.as_str()), ("$0.42", ABSENT));
        assert_eq!(rows[1].title, "Untitled");
        assert_eq!((rows[2].title.as_str(), rows[2].model.as_str(), rows[2].no_current_profile), ("a b", "Unknown model", true));
        assert_eq!(rows[2].figures.list_price, "$0.10");
        assert_eq!(rows[3].title.chars().count(), MAX_TITLE_CHARS + 1, "cut, with an ellipsis");
        assert!(rows[3].title.ends_with('…'));
        assert_eq!(rows.iter().map(|row| row.last_day.as_str()).collect::<Vec<_>>(), ["2026-12-13", "2026-12-13", "2026-12-12", "2026-12-11"]);
        // Their tokens are one column, whichever kinds were reported.
        let columns = figure_columns(&Figure::LISTED, lists[0].1.figures());
        assert_eq!(columns, [Figure::Tokens, Figure::Billed, Figure::ListPrice]);
        assert_eq!(ConversationList::Unsupported.figures().count(), 0);
    }

    /// A conversation's tokens are its input, output, cache reads and
    /// writes; its thinking is in its output already, and alone is no total.
    #[test]
    fn a_conversations_tokens_leave_out_thinking() {
        let figures = UsageFigures {
            input: Some(123_456),
            output: Some(23_456),
            cache_read: Some(12_345_678),
            cache_write: Some(2_345_678),
            thinking: Some(3_456),
            ..UsageFigures::default()
        };
        assert_eq!(shown_figures(&figures).tokens, ShownTokens { short: "14.8M".into(), exact: "14,838,268".into() });
        let some = |figures| all_tokens(&figures);
        assert_eq!(some(UsageFigures { cache_read: Some(0), ..UsageFigures::default() }), Some(0), "a reported 0 is 0");
        assert_eq!(some(UsageFigures { thinking: Some(9), ..UsageFigures::default() }), None);
        assert_eq!(some(UsageFigures { input: Some(u64::MAX), ..output(1) }), Some(u64::MAX));
    }

    /// A token count is drawn short and named in full; a cost, turns and
    /// requests are drawn as they are.
    #[test]
    fn only_token_counts_are_drawn_short() {
        let figures = UsageFigures {
            input: Some(999_950),
            requests: Some(12_345),
            turns: Some(1_000),
            billed: BTreeMap::from([("USD".to_string(), 1_234_560_000_000)]),
            ..output(12_345_678)
        };
        let shown = shown_figures(&figures);
        let cell = |figure: Figure| (figure.drawn(&shown).to_string(), figure.exact(&shown).to_string());
        let same = |text: &str| (text.to_string(), text.to_string());
        assert_eq!(cell(Figure::Input), ("1M".into(), "999,950".into()));
        assert_eq!(cell(Figure::Output), ("12.3M".into(), "12,345,678".into()));
        assert_eq!(cell(Figure::Thinking), same(ABSENT));
        assert_eq!(cell(Figure::Requests), same("12,345"));
        assert_eq!(cell(Figure::Turns), same("1,000"));
        assert_eq!(cell(Figure::Billed), same("$1234.56"));
    }

    /// `agents-billing-plan`, decision 11: under a host's totals, a table
    /// with a cost says whose row it is on; one without says nothing of it.
    #[test]
    fn the_totals_note_says_which_models_row_a_cost_is_on() {
        assert_eq!(totals_note(2, &[Figure::Input, Figure::Turns]), "2 conversations followed");
        let note = totals_note(2, &[Figure::Input, Figure::Billed]);
        assert!(note.starts_with("2 conversations followed. Billed is"), "{note}");
        assert!(note.ends_with(" A cost covers the whole turn, helper models included, on its main model's row."), "{note}");
    }

    /// Under the conversations: what `Tokens` adds up, and a cost column
    /// only when the totals' table doesn't explain it already.
    #[test]
    fn the_lists_note_says_what_tokens_are_and_what_the_totals_dont() {
        let tokens = "Tokens are input, output, cache reads and cache writes together; thinking is part of the output.";
        assert_eq!(list_note(&[Figure::Tokens, Figure::Billed], &[Figure::Input, Figure::Billed]).as_deref(), Some(tokens));
        let more = list_note(&[Figure::Tokens, Figure::Billed], &[Figure::Input]).unwrap();
        assert!(more.starts_with(tokens) && more.contains("Billed is the agent's own estimate"), "{more}");
        assert_eq!(list_note(&[Figure::Credits], &[]), None);
    }

    fn plan(profile: &str, agent: &str, label: Option<&str>, plan: Option<&str>) -> brindle_remote_protocol::client::UsagePlan {
        brindle_remote_protocol::client::UsagePlan {
            profile: Some(profile.into()),
            agent: agent.into(),
            billing: brindle_remote_protocol::client::UsageBilling::Subscription,
            label: label.map(Into::into),
            plan: plan.map(Into::into),
            reported_at: NOW.0 - 60,
        }
    }

    /// The spec's "Reported" and "Set by the profile": a plan shows beside
    /// the profile's limits, or alone with none; the profile's own `billing`
    /// replaces what the agent reported, and shows for a profile whose
    /// agent reported nothing; the label is bounded.
    #[test]
    fn each_profiles_plan_shows_beside_its_limits_or_alone() {
        let mut model = UsageModel::default();
        let asked = model.ask(vec![(Host::Local, HostAnswer::Waiting)]);
        let answered = UsageLedger {
            limits: vec![quota_report("claude", NOW.0 - 600, 100)],
            plans: vec![
                plan("Claude", "claude", Some("Claude Max"), Some("max")),
                plan("Codex", "codex-acp", Some(&"L".repeat(300)), None),
                plan("Plain", "plain", None, Some("pro")),
                plan("Bare", "bare", None, None),
                plan("Pinned", "claude", Some("Claude Pro"), None),
            ],
            ..ledger(vec![])
        };
        model.answer(asked, &Host::Local, HostAnswer::Answered(answered));
        model.set_profile_billing(vec![
            SetBilling { host: Host::Local, profile: "Pinned".into(), billing: ProfileBilling::Api },
            SetBilling { host: Host::Local, profile: "Copilot".into(), billing: ProfileBilling::Subscription },
            SetBilling { host: ssh("A8"), profile: "Elsewhere".into(), billing: ProfileBilling::Api },
        ]);
        let shown = model.limits(NOW);
        let plans: Vec<(&str, Option<&str>, bool)> =
            shown.iter().map(|shown| (shown.profile.as_str(), shown.plan.as_deref(), matches!(shown.read, LimitsRead::NoRead))).collect();
        let label = format!("{}…", "L".repeat(MAX_PLAN_CHARS));
        assert_eq!(
            plans,
            [
                ("Claude", Some("Claude Max"), false),
                ("Codex", Some(label.as_str()), true),
                ("Plain", Some("pro"), true),
                ("Pinned", Some("API, billed per use (set in the profile)"), true),
                ("Copilot", Some("Subscription (set in the profile)"), true),
            ],
            "beside the limits, else alone; no plan for `Bare`; another host's setting isn't here"
        );
        assert_eq!(shown[4].agent, "", "a setting names no agent");
        assert_eq!(shown[3].agent, "claude");
        assert_eq!(shown[0].reported_at, EpochSeconds(NOW.0 - 600), "the limits' own time");
        model.leave();
        assert!(model.limits(NOW).is_empty());
    }

    #[test]
    fn the_dump_line_names_the_period_hosts_rows_and_sum() {
        let mut model = UsageModel::default();
        let asked = model.ask(vec![(Host::Local, HostAnswer::Waiting), (ssh("A8"), HostAnswer::Offline("down".into()))]);
        assert!(model.describe(&[], "", &None).contains(" hosts=[\"this machine=waiting\", \"A8=offline\"] rows=[] sum=[] covered=0/2 "));
        model.answer(asked, &Host::Local, HostAnswer::Answered(ledger(vec![row(Some("Work"), "fake", Some("m1"), output(80))])));
        assert_eq!(
            model.describe(&profiles(&["Fake"]), "Period", &None),
            "--- settings section=Usage mode=form period=\"7 days\" hosts=[\"this machine=answered\", \"A8=offline\"] \
             rows=[\"this machine Work (no current profile) fake m1 output=80\"] sum=[output=80] covered=1/2 \
             field=\"Period\" error=None conversations=[\"this machine unsupported\"]\n"
        );
        assert_eq!(HostAnswer::NoLedger.word(), "no-ledger");
        assert_eq!(HostAnswer::Failed("x".into()).word(), "failed");
    }
}
