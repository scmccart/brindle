//! The ledger and how a report joins it (OpenSpec change
//! `agents-usage-ledger`, design decisions 5, 8 and 9).
//!
//! Per conversation and per figure, the ledger keeps an owner: the kind
//! that counts for it, ranked a total (`RunTotal` or `ConversationTotal`)
//! above `Turn` above `Records`. A lower kind than the owner changes
//! nothing; a higher one takes the figure over, taking back every
//! contribution the old owner made; the same kind adds (`Turn`) or
//! replaces (the totals and `Records`, by the change from the value last
//! taken). So the conversation's count always equals the agent's latest
//! figure, and nothing is counted twice. Nothing is reconciled silently:
//! the ledger never adjusts an agent's figure to match another.
//!
//! A cost goes to the row's amount paid for as the report says (OpenSpec
//! change `agents-billing-plan`, design decision 3), and the contribution
//! says so too: a figure's owner and last values are per currency, so an
//! agent process's total goes on across a change of its login, and only
//! the gain since is paid for the new way.

use std::collections::{BTreeMap, BTreeSet};

use brindle_remote_protocol::serde_json;
use brindle_transcript::Billing;

use super::{
    Day, DayKey, Figure, Figures, FiguresReport, Kind, LimitSource, LimitsReport, Origin, PlanReport, RowKey, RunId,
    Scope, UsageReport, YearMonth, bounded,
};

/// The most rows the ledger keeps before merging the oldest days, each
/// into its month's (design decision 9; `agents-billing-plan`, decision 4).
pub const MAX_ROWS: usize = 20_000;

/// The most conversations the ledger follows; past it, the longest idle is
/// retired.
pub const MAX_CONVERSATIONS: usize = 4096;

/// The most `(profile, agent)` limits kept; past it, the oldest report
/// goes.
pub const MAX_LIMITS: usize = 256;

/// The most `(profile, agent)` plans kept, as [`MAX_LIMITS`].
pub const MAX_PLANS: usize = MAX_LIMITS;

/// The longest limits value kept, encoded, in bytes (as the reader's
/// `MAX_FILES_ENTRY`).
pub const MAX_LIMITS_VALUE: usize = 4 * 1024;

/// The days kept apart however many rows there are, today included; also
/// how long an idle conversation is followed.
pub const KEEP_DAYS: u32 = 90;

/// How many contributions a figure of a conversation remembers before those
/// from before the last [`KEEP_DAYS`] merge, each into its month's
/// ([`to_merge`]).
pub const MERGE_PAST: usize = 64;

/// The most contributions a figure of a conversation remembers, those of
/// the last [`KEEP_DAYS`] included.
pub const MAX_CONTRIBUTIONS: usize = 512;

/// The most agent processes a figure of a conversation remembers the last
/// running total of; past it, the oldest is forgotten.
pub const MAX_RUNS: usize = 16;

/// The usage ledger of one host (design decision 3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ledger {
    pub(super) next_run: u64,
    pub(super) rows: BTreeMap<RowKey, Row>,
    pub(super) conversations: BTreeMap<ConversationKey, Conversation>,
    pub(super) limits: BTreeMap<LimitsKey, Limits>,
    /// How each profile's agent was last paid for (`agents-billing-plan`,
    /// decision 7).
    pub(super) plans: BTreeMap<LimitsKey, Plan>,
    /// The day the idle conversations were last retired; not kept in the
    /// file, so a loaded ledger retires at its first report.
    pub(super) checked: Option<Day>,
    /// Which conversations the core's sessions run ([`Ledger::hold`]); not
    /// kept in the file.
    pub(super) held: Held,
}

/// The conversations that a session of the core runs, whose agent process
/// may report them again however long they were idle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Held {
    /// Some session's isn't known yet.
    Unknown,
    These(BTreeSet<ConversationKey>),
}

impl Default for Held {
    fn default() -> Self {
        Held::These(BTreeSet::new())
    }
}

/// A row's figures and the agent's title, the newest seen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) title: Option<String>,
    pub(super) figures: Figures,
}

/// A conversation: the agent's name and its ACP session id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct ConversationKey {
    pub(super) agent: String,
    pub(super) session: String,
}

/// What the ledger follows of a conversation while it may report again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Conversation {
    /// The profile it started under, kept through continues under another.
    pub(super) profile: Option<String>,
    /// Its own title, the newest its session held (`agents-billing-plan`,
    /// decision 5).
    pub(super) title: Option<String>,
    /// Its first report came from a continue the ledger didn't know.
    pub(super) adopted: bool,
    pub(super) first_day: Day,
    pub(super) last_day: Day,
    pub(super) figures: BTreeMap<Figure, Owned>,
}

/// One figure of a conversation: its owner, the values last taken, and
/// where its counts went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Owned {
    pub(super) owner: Owner,
    pub(super) last: BTreeMap<LastKey, u64>,
    /// What a takeover took back, by model, which an adopted conversation's
    /// first total counts as new (it was this continue's own).
    pub(super) taken: BTreeMap<Option<String>, u64>,
    /// Oldest first.
    pub(super) contributions: Vec<Contribution>,
}

/// The kind that counts for a figure, without its run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Owner {
    RunTotal,
    ConversationTotal,
    Turn,
    Records,
}

impl Owner {
    fn of(kind: Kind) -> Owner {
        match kind {
            Kind::RunTotal(_) => Owner::RunTotal,
            Kind::ConversationTotal => Owner::ConversationTotal,
            Kind::Turn => Owner::Turn,
            Kind::Records => Owner::Records,
        }
    }

    fn rank(self) -> u8 {
        match self {
            Owner::RunTotal | Owner::ConversationTotal => 2,
            Owner::Turn => 1,
            Owner::Records => 0,
        }
    }

    pub(super) fn key(self) -> &'static str {
        match self {
            Owner::RunTotal => "run_total",
            Owner::ConversationTotal => "conversation_total",
            Owner::Turn => "turn",
            Owner::Records => "records",
        }
    }

    pub(super) fn from_key(key: &str) -> Option<Owner> {
        [Owner::RunTotal, Owner::ConversationTotal, Owner::Turn, Owner::Records]
            .into_iter()
            .find(|owner| owner.key() == key)
    }
}

/// Whose value was last taken: a run's (`RunTotal`), and a model's when the
/// report covered its model alone.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct LastKey {
    pub(super) run: Option<RunId>,
    pub(super) model: Option<String>,
}

/// An amount a figure added to a row of its conversation's profile and
/// agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Contribution {
    pub(super) day: DayKey,
    pub(super) model: Option<String>,
    /// How a cost's amount was paid for, which says where in the row it is;
    /// `Unknown` for every other figure.
    pub(super) billing: Billing,
    /// The agent process whose total made it, so that total falling takes
    /// back its own. `None` for every other kind, for processes' merged
    /// together, and in a file from before it was kept.
    pub(super) run: Option<RunId>,
    pub(super) amount: u64,
}

/// A profile's agent, whose limits and plan are kept.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct LimitsKey {
    pub(super) profile: Option<String>,
    pub(super) agent: String,
}

/// The limits last reported, as sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Limits {
    pub(super) source: LimitSource,
    pub(super) value: serde_json::Value,
    pub(super) reported_at: u64,
}

/// How a profile's agent was last paid for, as its login said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Plan {
    pub(super) billing: Billing,
    pub(super) label: Option<String>,
    pub(super) plan: Option<String>,
    pub(super) reported_at: u64,
}

/// What applying a report did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    Changed,
    Unchanged,
    /// The report wasn't kept; the ledger is as it was.
    Refused(Refusal),
}

/// Why a report wasn't kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// A limits value past its source's bound
    /// ([`LimitSource::max_value`]); the previous one stays.
    LimitsTooLarge { bytes: usize, max: usize },
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::LimitsTooLarge { bytes, max } => {
                write!(f, "the limits are {bytes} bytes, past {max}; the last ones stay")
            }
        }
    }
}

/// A change a report makes to a figure's count.
enum Delta {
    Add(u64),
    Fall(u64),
    None,
}

impl Delta {
    /// From the value last taken to `value`; a first value is counted even
    /// when it adds nothing, so a reported 0 shows as 0.
    fn between(previous: Option<u64>, baseline: u64, value: u64) -> Delta {
        let from = previous.unwrap_or(baseline);
        if value > from {
            Delta::Add(value - from)
        } else if value < from {
            Delta::Fall(from - value)
        } else if previous.is_none() {
            Delta::Add(0)
        } else {
            Delta::None
        }
    }
}

/// Where a conversation's rows are: its profile and agent.
struct Place<'a> {
    profile: &'a Option<String>,
    agent: &'a str,
}

impl Place<'_> {
    fn row(&self, day: DayKey, model: &Option<String>) -> RowKey {
        RowKey {
            day,
            profile: self.profile.clone(),
            agent: self.agent.to_string(),
            model: model.clone(),
        }
    }
}

impl Ledger {
    /// A new run's id, from the ledger's own counter: at `SPAWN_AGENT`,
    /// each `AGENT_RESTART` and a clear's new agent (design decision 4).
    pub fn new_run(&mut self) -> RunId {
        let run = RunId(self.next_run);
        self.next_run = self.next_run.saturating_add(1);
        run
    }

    /// A run a session already has (one adopted from its checkpoint): the
    /// counter moves past it, so a run minted later is never the same.
    pub fn note_run(&mut self, run: RunId) {
        self.next_run = self.next_run.max(run.0.saturating_add(1));
    }

    /// The conversations the core's sessions run now, each by its agent's
    /// name and its session id, or `None` while one of them isn't known
    /// yet (a session still being adopted). They stay followed however long
    /// they are idle: their agent process goes on from the totals it last
    /// reported, which a retired conversation would have forgotten. Said
    /// before each report the shell applies.
    pub fn hold(&mut self, conversations: Option<Vec<(&str, &str)>>) {
        let key = |(agent, session): (&str, &str)| ConversationKey { agent: bounded(agent), session: bounded(session) };
        self.held = match conversations {
            Some(conversations) => Held::These(conversations.into_iter().map(key).collect()),
            None => Held::Unknown,
        };
    }

    /// Folds `report` into the ledger on UTC day `day`, the day the shell
    /// read from the wall clock as it applied it.
    pub fn apply(&mut self, report: UsageReport, day: Day) -> Applied {
        let applied = match report {
            UsageReport::Figures(report) => self.apply_figures(report, day),
            UsageReport::Limits(report) => self.apply_limits(report),
            UsageReport::Plan(report) => self.apply_plan(report),
        };
        self.keep_bounds(day);
        applied
    }

    /// Whether the rows are still past [`MAX_ROWS`] with every old day
    /// merged: the save goes on over the bound, and the shell says so once.
    pub fn over_bound(&self) -> bool {
        self.rows.len() > MAX_ROWS
    }

    fn apply_figures(&mut self, report: FiguresReport, day: Day) -> Applied {
        let FiguresReport { conversation, profile, origin, model, scope, kind, reported } = report;
        let key = ConversationKey {
            agent: bounded(&conversation.agent),
            session: bounded(&conversation.session),
        };
        let title = conversation.title.as_deref().map(bounded);
        let model = model.as_deref().map(bounded);
        let mut entry = self.conversations.remove(&key).unwrap_or_else(|| Conversation {
            profile: profile.as_deref().map(bounded),
            title: None,
            adopted: origin == Origin::Continued,
            first_day: day,
            last_day: day,
            figures: BTreeMap::new(),
        });
        entry.first_day = entry.first_day.min(day);
        entry.last_day = entry.last_day.max(day);
        let adopted = entry.adopted;
        let place = Place { profile: &entry.profile, agent: &key.agent };
        let scoped = match scope {
            Scope::Whole => None,
            Scope::ThisModel => model.clone(),
        };
        let incoming = Owner::of(kind);
        for (figure, billing, value) in reported.entries() {
            let owned = entry.figures.entry(figure.clone()).or_insert_with(|| Owned {
                owner: incoming,
                last: BTreeMap::new(),
                taken: BTreeMap::new(),
                contributions: Vec::new(),
            });
            if incoming.rank() < owned.owner.rank() {
                continue;
            }
            if incoming != owned.owner {
                take_over(&mut self.rows, &place, &figure, owned, incoming);
            }
            let delta = match kind {
                Kind::Turn => Delta::Add(value),
                Kind::RunTotal(run) => {
                    let last = LastKey { run: Some(run), model: scoped.clone() };
                    let previous = owned.last.insert(last, value);
                    forget_old_runs(&mut owned.last);
                    // A new process's total starts from nothing, whatever
                    // the conversation's origin.
                    Delta::between(previous, 0, value)
                }
                Kind::ConversationTotal | Kind::Records => {
                    let last = LastKey { run: None, model: scoped.clone() };
                    let previous = owned.last.insert(last, value);
                    // A continue the ledger doesn't know: what the agent
                    // reports first was spent before, but what a takeover
                    // took back was this continue's own.
                    let baseline = match (previous, adopted) {
                        (None, true) => value.saturating_sub(take_credit(&mut owned.taken, scope, &scoped)),
                        (Some(_), true) | (None, false) | (Some(_), false) => 0,
                    };
                    Delta::between(previous, baseline, value)
                }
            };
            match delta {
                Delta::Add(amount) => {
                    let row = self.rows.entry(place.row(DayKey::Day(day), &model)).or_default();
                    row.figures.add(&figure, billing, amount);
                    let contribution = Contribution { day: DayKey::Day(day), model: model.clone(), billing, run: kind.run(), amount };
                    contribute(&mut self.rows, &place, &figure, owned, contribution, day);
                }
                Delta::Fall(amount) => {
                    let only = match scope {
                        Scope::Whole => None,
                        Scope::ThisModel => Some(&model),
                    };
                    take_back_newest(&mut self.rows, &place, &figure, owned, amount, kind.run(), only);
                }
                Delta::None => {}
            }
        }
        // The agent's title, the newest, on the row the report counted on.
        if let Some(row) = self.rows.get_mut(&place.row(DayKey::Day(day), &model))
            && title.is_some()
        {
            row.title = title;
        }
        self.conversations.insert(key, entry);
        Applied::Changed
    }

    fn apply_limits(&mut self, report: LimitsReport) -> Applied {
        let LimitsReport { profile, agent, source, value, reported_at } = report;
        let bytes = serde_json::to_vec(&value).map_or(usize::MAX, |encoded| encoded.len());
        let max = source.max_value();
        if bytes > max {
            return Applied::Refused(Refusal::LimitsTooLarge { bytes, max });
        }
        let key = LimitsKey {
            profile: profile.as_deref().map(bounded),
            agent: bounded(&agent),
        };
        // The latest report stands, whatever its source: a process that
        // offers quota reports no other source (OpenSpec change
        // `agents-quota-status`, decision 6, gated in the reducer), so a
        // fallback here comes from a process that doesn't, and it is what
        // the agent says now.
        let limits = Limits { source, value, reported_at };
        if self.limits.get(&key) == Some(&limits) {
            return Applied::Unchanged;
        }
        self.limits.insert(key.clone(), limits);
        while self.limits.len() > MAX_LIMITS {
            let oldest = self
                .limits
                .iter()
                .filter(|(other, _)| **other != key)
                .min_by_key(|(_, limits)| limits.reported_at)
                .map(|(other, _)| other.clone());
            match oldest {
                Some(oldest) => self.limits.remove(&oldest),
                None => break,
            };
        }
        Applied::Changed
    }

    fn apply_plan(&mut self, report: PlanReport) -> Applied {
        let PlanReport { profile, agent, billing, label, plan, reported_at } = report;
        let key = LimitsKey {
            profile: profile.as_deref().map(bounded),
            agent: bounded(&agent),
        };
        let plan = Plan {
            billing,
            label: label.as_deref().map(bounded),
            plan: plan.as_deref().map(bounded),
            reported_at,
        };
        if self.plans.get(&key) == Some(&plan) {
            return Applied::Unchanged;
        }
        self.plans.insert(key.clone(), plan);
        while self.plans.len() > MAX_PLANS {
            let oldest = self
                .plans
                .iter()
                .filter(|(other, _)| **other != key)
                .min_by_key(|(_, plan)| plan.reported_at)
                .map(|(other, _)| other.clone());
            match oldest {
                Some(oldest) => self.plans.remove(&oldest),
                None => break,
            };
        }
        Applied::Changed
    }

    /// The title of `agent`'s conversation `session`, as its session now
    /// holds it (`agents-billing-plan`, decision 5): kept for one the
    /// ledger follows, and nothing for any other.
    pub fn name_conversation(&mut self, agent: &str, session: &str, title: Option<&str>) -> Applied {
        let title = title.map(bounded).filter(|title| !title.trim().is_empty());
        let key = ConversationKey { agent: bounded(agent), session: bounded(session) };
        match self.conversations.get_mut(&key) {
            // A session continued by a new agent process has no title until
            // the agent says it again: the last one stays.
            Some(conversation) if title.is_some() && conversation.title != title => {
                conversation.title = title;
                Applied::Changed
            }
            Some(_) | None => Applied::Unchanged,
        }
    }

    /// Retires idle conversations once a day and past
    /// [`MAX_CONVERSATIONS`], and merges old days past [`MAX_ROWS`].
    fn keep_bounds(&mut self, today: Day) {
        if self.checked != Some(today) || self.conversations.len() > MAX_CONVERSATIONS {
            self.retire(today);
            self.checked = match self.held {
                Held::These(_) => Some(today),
                // Once every session's is known.
                Held::Unknown => None,
            };
        }
        if self.rows.len() > MAX_ROWS {
            self.merge_old_days(today);
        }
    }

    /// Stops following the conversations idle for [`KEEP_DAYS`], and past
    /// [`MAX_CONVERSATIONS`] the longest idle, but none a session runs
    /// ([`Ledger::hold`]). Their rows keep their figures; a later continue
    /// of one is in a new agent process and a continue the ledger doesn't
    /// know, so nothing is counted twice.
    pub(super) fn retire(&mut self, today: Day) {
        let none = BTreeSet::new();
        let held = match &self.held {
            Held::These(held) => {
                self.conversations.retain(|key, conversation| {
                    held.contains(key) || today.number().saturating_sub(conversation.last_day.number()) < KEEP_DAYS
                });
                held
            }
            Held::Unknown => &none,
        };
        while self.conversations.len() > MAX_CONVERSATIONS {
            let idlest = self
                .conversations
                .iter()
                .filter(|(key, _)| !held.contains(key))
                .min_by_key(|(_, conversation)| conversation.last_day)
                .map(|(key, _)| key.clone());
            match idlest {
                Some(key) => self.conversations.remove(&key),
                None => break,
            };
        }
    }

    /// Merges the rows of the days before the last [`KEEP_DAYS`], oldest
    /// first, into one row per UTC month, profile, agent and model
    /// (`agents-billing-plan`, decision 4) until the rows are within
    /// [`MAX_ROWS`]: the all-time totals are unchanged and no day of the
    /// last 90 is touched. The `Before` rows an older build made can't be
    /// split, and stay.
    pub(super) fn merge_old_days(&mut self, today: Day) {
        let first_kept = today.minus(KEEP_DAYS - 1);
        let mut old_days: Vec<Day> = self
            .rows
            .keys()
            .filter_map(|key| match key.day {
                DayKey::Day(day) if day < first_kept => Some(day),
                DayKey::Day(_) | DayKey::Month(_) | DayKey::Before => None,
            })
            .collect();
        old_days.sort();
        old_days.dedup();
        let mut merged_through = None;
        for day in old_days {
            if self.rows.len() <= MAX_ROWS {
                break;
            }
            let keys: Vec<RowKey> = self.rows.keys().filter(|key| key.day == DayKey::Day(day)).cloned().collect();
            let month = DayKey::Month(YearMonth::of(day));
            for key in keys {
                let Some(row) = self.rows.remove(&key) else {
                    continue;
                };
                let merged = self.rows.entry(RowKey { day: month, ..key }).or_default();
                merged.figures.merge(&row.figures);
                if row.title.is_some() {
                    merged.title = row.title;
                }
            }
            merged_through = Some(day);
        }
        let Some(through) = merged_through else {
            return;
        };
        for conversation in self.conversations.values_mut() {
            for owned in conversation.figures.values_mut() {
                for contribution in &mut owned.contributions {
                    if let DayKey::Day(day) = contribution.day
                        && day <= through
                    {
                        contribution.day = DayKey::Month(YearMonth::of(day));
                    }
                }
            }
        }
    }
}

/// Gives a figure to a higher kind (or another total): every contribution
/// the old owner made is taken back from its rows, and remembered by model
/// for an adopted conversation's first total.
fn take_over(rows: &mut BTreeMap<RowKey, Row>, place: &Place<'_>, figure: &Figure, owned: &mut Owned, owner: Owner) {
    owned.taken.clear();
    for contribution in owned.contributions.drain(..) {
        if let Some(row) = rows.get_mut(&place.row(contribution.day, &contribution.model)) {
            row.figures.take(figure, contribution.billing, contribution.amount);
        }
        let taken = owned.taken.entry(contribution.model).or_default();
        *taken = taken.saturating_add(contribution.amount);
    }
    owned.owner = owner;
    owned.last.clear();
}

/// What a takeover took back that an adopted conversation's first total of
/// `model` (or of the whole conversation) counts as new, used once.
fn take_credit(taken: &mut BTreeMap<Option<String>, u64>, scope: Scope, model: &Option<String>) -> u64 {
    match scope {
        Scope::Whole => {
            let all = taken.values().fold(0u64, |sum, amount| sum.saturating_add(*amount));
            taken.clear();
            all
        }
        Scope::ThisModel => taken.remove(model).unwrap_or(0),
    }
}

/// Records `made`, which its row already holds, with the newest
/// contribution when that went to the same place. Two that [`to_merge`]
/// names are merged into the older's row, the newer's amount moved there,
/// so every contribution names the row that holds it.
fn contribute(
    rows: &mut BTreeMap<RowKey, Row>,
    place: &Place<'_>,
    figure: &Figure,
    owned: &mut Owned,
    made: Contribution,
    today: Day,
) {
    if made.amount == 0 {
        return;
    }
    match owned.contributions.last_mut() {
        Some(newest)
            if (newest.day, &newest.model, newest.billing, newest.run) == (made.day, &made.model, made.billing, made.run) =>
        {
            newest.amount = newest.amount.saturating_add(made.amount);
            return;
        }
        Some(_) | None => owned.contributions.push(made),
    }
    while let Some((older, newer)) = to_merge(&owned.contributions, today) {
        let newer = owned.contributions.remove(newer);
        let older = &mut owned.contributions[older];
        if (newer.day, &newer.model) != (older.day, &older.model) {
            if let Some(row) = rows.get_mut(&place.row(newer.day, &newer.model)) {
                row.figures.take(figure, newer.billing, newer.amount);
            }
            let row = rows.entry(place.row(older.day, &older.model)).or_default();
            row.figures.add(figure, newer.billing, newer.amount);
        }
        older.amount = older.amount.saturating_add(newer.amount);
        if older.run != newer.run {
            older.run = None;
        }
    }
}

/// The two contributions to merge next, the older first, if any
/// (`agents-billing-plan`, decision 4). Never two paid for in different
/// ways, and the all-time totals never change. What a merge may move grows
/// with how many there are:
///
/// - up to [`MERGE_PAST`]: none merge.
/// - past it: two of one row and agent process, which moves nothing; else
///   two of one model and UTC month, both before the last [`KEEP_DAYS`].
///   Every day of the last 90, every month and every model's total stay
///   exact, so a figure may remember more than [`MERGE_PAST`]: one for each
///   day, model, way of paying and process of those 90 days, and one for
///   each month before.
/// - past [`MAX_CONTRIBUTIONS`], more than five of those on every one of
///   the 90 days: the first there is of two of one row, whatever their
///   processes, which still moves nothing; two old ones of a month,
///   whatever their models; two of a month and model; and two of a month.
///   A day's amount may then be counted on an earlier day of its month, or
///   on another model; the months stay exact.
/// - with not even that, which takes contributions in over 170 different
///   months: two paid for the same way, the newer's amount moving to an
///   earlier month. Some two of any four are such, so the bound holds.
///
/// Each time it is the pair whose newer one is oldest, with the nearest
/// before it, so an amount moves as little as it can.
fn to_merge(contributions: &[Contribution], today: Day) -> Option<(usize, usize)> {
    if contributions.len() <= MERGE_PAST {
        return None;
    }
    let first_kept = today.minus(KEEP_DAYS - 1);
    let old = |made: &Contribution| match made.day {
        DayKey::Day(day) => day < first_kept,
        DayKey::Month(_) | DayKey::Before => true,
    };
    let month = |made: &Contribution| match made.day {
        DayKey::Day(day) => Some(YearMonth::of(day)),
        DayKey::Month(month) => Some(month),
        DayKey::Before => None,
    };
    let lossless = alike(contributions, |made| Some((made.day, &made.model, made.billing, made.run)))
        .or_else(|| alike(contributions, |made| old(made).then(|| (month(made), &made.model, made.billing))));
    if lossless.is_some() || contributions.len() <= MAX_CONTRIBUTIONS {
        return lossless;
    }
    alike(contributions, |made| Some((made.day, &made.model, made.billing)))
        .or_else(|| alike(contributions, |made| old(made).then(|| (month(made), made.billing))))
        .or_else(|| alike(contributions, |made| Some((month(made), &made.model, made.billing))))
        .or_else(|| alike(contributions, |made| Some((month(made), made.billing))))
        .or_else(|| alike(contributions, |made| Some(made.billing)))
}

/// The first contribution, oldest first, with the same `key` as one before
/// it, after the nearest such one; one with no key is like no other.
fn alike<'a, K: Ord>(contributions: &'a [Contribution], key: impl Fn(&'a Contribution) -> Option<K>) -> Option<(usize, usize)> {
    let mut seen = BTreeMap::new();
    contributions.iter().enumerate().find_map(|(at, made)| Some((seen.insert(key(made)?, at)?, at)))
}

/// Takes `amount` back from the contributions (of `only`'s model when
/// given), so a total that falls lowers the count by as much: those of
/// `run`, whose total fell, first, then those that name no process, then
/// the others', the newest first among each.
fn take_back_newest(
    rows: &mut BTreeMap<RowKey, Row>,
    place: &Place<'_>,
    figure: &Figure,
    owned: &mut Owned,
    mut amount: u64,
    run: Option<RunId>,
    only: Option<&Option<String>>,
) {
    let mut order: Vec<&mut Contribution> = owned
        .contributions
        .iter_mut()
        .rev()
        .filter(|contribution| only.is_none_or(|model| *model == contribution.model))
        .collect();
    // Stable, so each stays newest first.
    order.sort_by_key(|contribution| (contribution.run != run, contribution.run.is_some()));
    for contribution in order {
        if amount == 0 {
            break;
        }
        let taken = amount.min(contribution.amount);
        contribution.amount -= taken;
        amount -= taken;
        if let Some(row) = rows.get_mut(&place.row(contribution.day, &contribution.model)) {
            row.figures.take(figure, contribution.billing, taken);
        }
    }
    owned.contributions.retain(|contribution| contribution.amount > 0);
}

/// Forgets the oldest runs' last totals past [`MAX_RUNS`]: run ids grow, so
/// the smallest is the oldest process.
fn forget_old_runs(last: &mut BTreeMap<LastKey, u64>) {
    loop {
        let runs: Vec<RunId> = last.keys().filter_map(|key| key.run).collect();
        let mut distinct = runs.clone();
        distinct.sort();
        distinct.dedup();
        if distinct.len() <= MAX_RUNS {
            return;
        }
        let oldest = distinct[0];
        last.retain(|key, _| key.run != Some(oldest));
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::query::Listing;
    use super::super::{ConversationRef, Costs, Counted, Currency, Span};
    use super::*;

    pub(in super::super) const DAY: Day = Day::new(20_800);

    pub(in super::super) fn conversation(agent: &str, session: &str) -> ConversationRef {
        ConversationRef { agent: agent.into(), title: None, session: session.into() }
    }

    /// A report of `figures` for `agent`'s conversation `session` under
    /// profile `Claude`, of `kind`, on model `model`: a cost's when they
    /// hold one, paid for as it says.
    pub(in super::super) fn report(session: &str, kind: Kind, model: Option<&str>, figures: Figures) -> UsageReport {
        let cost = figures.cost.iter().next().map(|(billing, currency, nano)| Counted::Cost { currency: currency.clone(), nano, billing });
        UsageReport::Figures(FiguresReport {
            conversation: conversation("agent", session),
            profile: Some("Claude".into()),
            origin: Origin::New,
            model: model.map(str::to_string),
            scope: Scope::Whole,
            kind,
            reported: cost.unwrap_or_else(|| Counted::Counts(Box::new(figures))),
        })
    }

    pub(in super::super) fn tokens(input: u64, output: u64) -> Figures {
        Figures { input: Some(input), output: Some(output), ..Default::default() }
    }

    /// A cost of unknown payment.
    pub(in super::super) fn usd(nano: u64) -> Figures {
        paid(Billing::Unknown, nano)
    }

    /// A cost in USD paid for as `billing` says.
    pub(in super::super) fn paid(billing: Billing, nano: u64) -> Figures {
        Figures { cost: Costs::one(billing, "USD", nano), ..Default::default() }
    }

    /// The USD costs billed, of a subscription and of unknown payment.
    fn costs_of(figures: &Figures) -> [Option<u64>; 3] {
        let usd = Figure::Cost(Currency::new("USD").unwrap());
        super::super::BILLINGS.map(|billing| figures.get(&usd, billing))
    }

    fn turn() -> Figures {
        Figures { turns: Some(1), ..Default::default() }
    }

    /// Every row's figures summed: the ledger's all-time totals.
    pub(in super::super) fn all_time(ledger: &Ledger) -> Figures {
        let mut sum = Figures::default();
        for row in ledger.rows.values() {
            sum.merge(&row.figures);
        }
        sum
    }

    fn row<'a>(ledger: &'a Ledger, day: Day, model: Option<&str>) -> &'a Figures {
        &ledger
            .rows
            .get(&RowKey {
                day: DayKey::Day(day),
                profile: Some("Claude".into()),
                agent: "agent".into(),
                model: model.map(str::to_string),
            })
            .unwrap_or_else(|| panic!("no row for {day:?} {model:?}: {:?}", ledger.rows.keys()))
            .figures
    }

    fn usd_of(figures: &Figures) -> Option<u64> {
        figures.get(&Figure::Cost(Currency::new("USD").unwrap()), Billing::Unknown)
    }

    /// Spec "A turn is counted".
    #[test]
    fn a_turn_adds_its_figures_and_one_turn() {
        let mut ledger = Ledger::default();
        let model = Some("claude-sonnet-5-5");
        assert_eq!(ledger.apply(report("s1", Kind::Turn, model, tokens(1200, 80)), DAY), Applied::Changed);
        ledger.apply(report("s1", Kind::Turn, model, turn()), DAY);
        let figures = row(&ledger, DAY, model);
        assert_eq!((figures.input, figures.output, figures.turns), (Some(1200), Some(80), Some(1)));
        // The next turn adds, on its own day.
        ledger.apply(report("s1", Kind::Turn, model, tokens(300, 20)), DAY);
        ledger.apply(report("s1", Kind::Turn, model, tokens(5, 1)), Day::new(20_801));
        assert_eq!(row(&ledger, DAY, model).input, Some(1500));
        assert_eq!(row(&ledger, Day::new(20_801), model).input, Some(5));
    }

    /// Absent is not zero (`types R7`, spec "No cost reported").
    #[test]
    fn a_figure_nothing_reported_stays_absent() {
        let mut ledger = Ledger::default();
        ledger.apply(report("s1", Kind::Turn, None, tokens(10, 0)), DAY);
        let figures = row(&ledger, DAY, None);
        assert_eq!((figures.input, figures.output, figures.thinking), (Some(10), Some(0), None));
        assert!(figures.cost.is_empty());
    }

    /// Spec "A cost grows" and "A total falls".
    #[test]
    fn a_total_replaces_and_a_fall_takes_back() {
        let mut ledger = Ledger::default();
        let run = Kind::RunTotal(ledger.new_run());
        ledger.apply(report("s1", run, None, usd(100_000_000)), DAY);
        ledger.apply(report("s1", run, None, usd(250_000_000)), DAY);
        assert_eq!(usd_of(row(&ledger, DAY, None)), Some(250_000_000));
        // The same total again changes nothing.
        ledger.apply(report("s1", run, None, usd(250_000_000)), DAY);
        assert_eq!(usd_of(row(&ledger, DAY, None)), Some(250_000_000));
        ledger.apply(report("s1", run, None, usd(200_000_000)), DAY);
        assert_eq!(usd_of(&all_time(&ledger)), Some(200_000_000));
    }

    /// A fall is taken from the newest contributions first, across days.
    #[test]
    fn a_fall_takes_back_the_newest_days_first() {
        let mut ledger = Ledger::default();
        let total = Kind::ConversationTotal;
        ledger.apply(report("s1", total, None, tokens(100, 0)), DAY);
        ledger.apply(report("s1", total, None, tokens(130, 0)), Day::new(20_801));
        ledger.apply(report("s1", total, None, tokens(110, 0)), Day::new(20_802));
        assert_eq!(row(&ledger, DAY, None).input, Some(100));
        assert_eq!(row(&ledger, Day::new(20_801), None).input, Some(10));
        // Past every contribution: the count is never negative.
        ledger.apply(report("s1", total, None, tokens(40, 0)), Day::new(20_802));
        assert_eq!(row(&ledger, DAY, None).input, Some(40));
        assert_eq!(row(&ledger, Day::new(20_801), None).input, Some(0));
        assert_eq!(all_time(&ledger).input, Some(40));
    }

    /// Spec "A new agent process": a new run's total adds to the earlier
    /// runs'.
    #[test]
    fn a_new_runs_total_adds_to_the_earlier_runs() {
        let mut ledger = Ledger::default();
        let first = Kind::RunTotal(ledger.new_run());
        ledger.apply(report("s1", first, None, usd(9_000_000)), DAY);
        let second = Kind::RunTotal(ledger.new_run());
        assert_ne!(first, second);
        ledger.apply(report("s1", second, None, usd(5_000_000)), DAY);
        assert_eq!(usd_of(&all_time(&ledger)), Some(14_000_000));
        // The first run reporting its same total again adds nothing.
        ledger.apply(report("s1", first, None, usd(9_000_000)), DAY);
        assert_eq!(usd_of(&all_time(&ledger)), Some(14_000_000));
    }

    /// A run adopted from a checkpoint moves the counter past it; one
    /// behind it changes nothing.
    #[test]
    fn a_noted_run_is_never_minted_again() {
        let mut ledger = Ledger::default();
        assert_eq!(ledger.new_run(), RunId(0));
        ledger.note_run(RunId(7));
        assert_eq!(ledger.new_run(), RunId(8));
        ledger.note_run(RunId(2));
        assert_eq!(ledger.new_run(), RunId(9));
        ledger.note_run(RunId(u64::MAX));
        assert_eq!(ledger.new_run(), RunId(u64::MAX));
    }

    /// Spec "Codex's rollout total": the turn's figures give way to the
    /// conversation's total, and nothing is counted twice.
    #[test]
    fn a_higher_kind_takes_over_and_the_old_contributions_go() {
        let mut ledger = Ledger::default();
        let model = Some("gpt-5.4-codex");
        ledger.apply(report("s1", Kind::Turn, model, tokens(3411, 7)), DAY);
        let rollout = Figures { input: Some(14_269 - 11_008), cache_read: Some(11_008), ..Default::default() };
        ledger.apply(report("s1", Kind::ConversationTotal, model, rollout), DAY);
        let figures = row(&ledger, DAY, model);
        assert_eq!((figures.input, figures.cache_read), (Some(3261), Some(11_008)));
        // Output wasn't in the total: the turn still owns it.
        assert_eq!(figures.output, Some(7));
        // A later turn's input is lower than the owner: nothing.
        ledger.apply(report("s1", Kind::Turn, model, tokens(500, 3)), DAY);
        let figures = row(&ledger, DAY, model);
        assert_eq!((figures.input, figures.output), (Some(3261), Some(10)));
    }

    /// Spec "Copilot's credits": records fill only what no total or turn
    /// covers.
    #[test]
    fn a_lower_kind_changes_nothing_it_doesnt_own() {
        let mut ledger = Ledger::default();
        let run = Kind::RunTotal(ledger.new_run());
        ledger.apply(report("s1", run, None, tokens(16_661, 40)), DAY);
        let records = Figures {
            input: Some(99_999),
            credits_nano: Some(1_250_000_000),
            premium_milli: Some(1000),
            ..Default::default()
        };
        ledger.apply(report("s1", Kind::Records, None, records), DAY);
        let figures = row(&ledger, DAY, None);
        assert_eq!((figures.input, figures.credits_nano, figures.premium_milli), (Some(16_661), Some(1_250_000_000), Some(1000)));
        // Records growing replace their own figures.
        let more = Figures { credits_nano: Some(2_000_000_000), ..Default::default() };
        ledger.apply(report("s1", Kind::Records, None, more), DAY);
        assert_eq!(row(&ledger, DAY, None).credits_nano, Some(2_000_000_000));
    }

    /// Spec "A conversation from before the ledger": an adopted
    /// conversation's first total is a baseline.
    #[test]
    fn an_adopted_conversations_first_total_is_already_spent() {
        let mut ledger = Ledger::default();
        let adopted = |figures| {
            let UsageReport::Figures(mut report) = report("s9", Kind::ConversationTotal, None, figures) else {
                unreachable!()
            };
            report.origin = Origin::Continued;
            UsageReport::Figures(report)
        };
        ledger.apply(adopted(tokens(40_000, 0)), DAY);
        assert_eq!(row(&ledger, DAY, None).input, Some(0));
        ledger.apply(adopted(tokens(52_000, 0)), DAY);
        assert_eq!(all_time(&ledger).input, Some(12_000));
        // Its runs' and turns' figures are its own and count in full.
        let UsageReport::Figures(mut cost) = report("s9", Kind::RunTotal(RunId(4)), None, usd(5)) else {
            unreachable!()
        };
        cost.origin = Origin::Continued;
        ledger.apply(UsageReport::Figures(cost), DAY);
        assert_eq!(usd_of(&all_time(&ledger)), Some(5));
    }

    /// An adopted conversation whose turn came before its first total:
    /// the turn was this continue's own, so it stays counted.
    #[test]
    fn an_adopted_takeover_keeps_the_continues_own_turn() {
        let mut ledger = Ledger::default();
        let continued = |kind, figures| {
            let UsageReport::Figures(mut report) = report("s9", kind, None, figures) else { unreachable!() };
            report.origin = Origin::Continued;
            UsageReport::Figures(report)
        };
        ledger.apply(continued(Kind::Turn, tokens(300, 0)), DAY);
        ledger.apply(continued(Kind::ConversationTotal, tokens(40_300, 0)), DAY);
        assert_eq!(all_time(&ledger).input, Some(300));
        ledger.apply(continued(Kind::ConversationTotal, tokens(40_500, 0)), DAY);
        assert_eq!(all_time(&ledger).input, Some(500));
    }

    /// Spec "Each currency apart".
    #[test]
    fn currencies_are_kept_apart() {
        let mut ledger = Ledger::default();
        let eur = Figures { cost: Costs::one(Billing::Unknown, "EUR", 7), ..Default::default() };
        ledger.apply(report("s1", Kind::RunTotal(RunId(0)), None, usd(5)), DAY);
        ledger.apply(report("s2", Kind::RunTotal(RunId(1)), None, eur), DAY);
        let figures = row(&ledger, DAY, None);
        assert_eq!(figures.cost.iter().count(), 2);
        assert_eq!(usd_of(figures), Some(5));
    }

    /// `agents-billing-plan` specs "An API key" and "A subscription": each
    /// apart, in the row and in the sum.
    #[test]
    fn a_cost_is_kept_by_how_it_was_paid_for() {
        let mut ledger = Ledger::default();
        ledger.apply(report("s1", Kind::RunTotal(RunId(0)), None, paid(Billing::Billed, 250)), DAY);
        ledger.apply(report("s2", Kind::RunTotal(RunId(1)), None, paid(Billing::Subscription, 250)), DAY);
        ledger.apply(report("s3", Kind::RunTotal(RunId(2)), None, usd(50)), DAY);
        assert_eq!(costs_of(row(&ledger, DAY, None)), [Some(250), Some(250), Some(50)]);
        assert_eq!(costs_of(&all_time(&ledger)), [Some(250), Some(250), Some(50)]);
    }

    /// Spec "A login changed mid-conversation": the run's total goes on,
    /// and only the gain is paid for the new way.
    #[test]
    fn a_login_changed_mid_run_splits_the_cost_at_the_change() {
        let mut ledger = Ledger::default();
        let run = Kind::RunTotal(RunId(0));
        ledger.apply(report("s1", run, None, paid(Billing::Subscription, 100)), DAY);
        ledger.apply(report("s1", run, None, paid(Billing::Billed, 250)), DAY);
        assert_eq!(costs_of(row(&ledger, DAY, None)), [Some(150), Some(100), None]);
        // The same total under the new login adds nothing.
        ledger.apply(report("s1", run, None, paid(Billing::Billed, 250)), DAY);
        assert_eq!(costs_of(row(&ledger, DAY, None)), [Some(150), Some(100), None]);
        // A fall comes out of where the newest went, then the one before,
        // whatever pays for it now.
        ledger.apply(report("s1", run, None, paid(Billing::Unknown, 200)), DAY);
        assert_eq!(costs_of(row(&ledger, DAY, None)), [Some(100), Some(100), None]);
        ledger.apply(report("s1", run, None, paid(Billing::Unknown, 60)), DAY);
        assert_eq!(costs_of(row(&ledger, DAY, None)), [Some(0), Some(60), None]);
    }

    /// `agents-billing-plan`, decision 3: a process's total that falls takes
    /// back what that process added, not what a newer one was billed.
    #[test]
    fn a_fall_takes_back_its_own_processs_cost_first() {
        let mut ledger = Ledger::default();
        let (first, second) = (Kind::RunTotal(RunId(0)), Kind::RunTotal(RunId(1)));
        ledger.apply(report("s1", first, None, paid(Billing::Subscription, 300)), DAY);
        ledger.apply(report("s1", second, None, paid(Billing::Billed, 120)), DAY);
        ledger.apply(report("s1", first, None, paid(Billing::Subscription, 250)), DAY);
        assert_eq!(costs_of(&all_time(&ledger)), [Some(120), Some(250), None]);
        // So it does from a saved ledger, across days.
        let mut again = super::super::file::decode(&super::super::file::encode(&ledger).unwrap()).unwrap();
        again.apply(report("s1", second, None, paid(Billing::Billed, 150)), Day::new(20_801));
        again.apply(report("s1", first, None, paid(Billing::Subscription, 10)), Day::new(20_801));
        assert_eq!(costs_of(&all_time(&again)), [Some(150), Some(10), None]);
    }

    /// What names no process (a contribution an older build made, or two
    /// processes' merged) is taken back before another process's, and
    /// another's only so the conversation's sum stays right.
    #[test]
    fn a_fall_past_its_own_process_takes_the_unnamed_next() {
        let mut ledger = Ledger::default();
        let (first, second) = (Kind::RunTotal(RunId(0)), Kind::RunTotal(RunId(1)));
        ledger.apply(report("s1", first, None, paid(Billing::Subscription, 100)), DAY);
        let key = ConversationKey { agent: "agent".into(), session: "s1".into() };
        for owned in ledger.conversations.get_mut(&key).unwrap().figures.values_mut() {
            owned.contributions[0].run = None;
        }
        ledger.apply(report("s1", first, None, paid(Billing::Subscription, 130)), DAY);
        ledger.apply(report("s1", second, None, paid(Billing::Billed, 50)), DAY);
        ledger.apply(report("s1", first, None, paid(Billing::Subscription, 60)), DAY);
        assert_eq!(costs_of(&all_time(&ledger)), [Some(50), Some(60), None]);
        assert_eq!(cost_contributions(&ledger).iter().map(|made| (made.run, made.amount)).collect::<Vec<_>>(), [
            (None, 60),
            (Some(RunId(1)), 50)
        ]);
        for owned in ledger.conversations.get_mut(&key).unwrap().figures.values_mut() {
            owned.contributions.remove(0);
        }
        ledger.apply(report("s1", first, None, paid(Billing::Subscription, 50)), DAY);
        assert_eq!(cost_contributions(&ledger).iter().map(|made| made.amount).sum::<u64>(), 40);
    }

    /// Random totals of four processes, each rising and falling, against
    /// each process's own count: every way of paying is exact. Few enough
    /// that none merge, since merging two of a day forgets which of the
    /// day's amounts came last.
    #[test]
    fn totals_that_rise_and_fall_keep_each_way_of_paying() {
        let mut state = 0x0dd0_5eed_0bad_cafeu64;
        let mut below = move |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        for round in 0..100 {
            let mut ledger = Ledger::default();
            let mut stacks: [Vec<(usize, u64)>; 4] = Default::default();
            let mut day = 20_700;
            for _ in 0..MERGE_PAST {
                day += u32::from(below(4) == 0);
                let (run, way) = (below(4) as usize, below(3) as usize);
                let stack = &mut stacks[run];
                if below(4) == 0 {
                    let mut fall = below(80);
                    while let Some((_, amount)) = stack.last_mut().filter(|_| fall > 0) {
                        let taken = fall.min(*amount);
                        *amount -= taken;
                        fall -= taken;
                        if *amount == 0 {
                            stack.pop();
                        }
                    }
                } else {
                    stack.push((way, below(50) + 1));
                }
                let total = stack.iter().map(|(_, amount)| amount).sum();
                let kind = Kind::RunTotal(RunId(run as u64));
                ledger.apply(report("s1", kind, None, paid(super::super::BILLINGS[way], total)), Day::new(day));
                if below(30) == 0 {
                    ledger = super::super::file::decode(&super::super::file::encode(&ledger).unwrap()).unwrap();
                }
            }
            let mut want = [0; 3];
            for (way, amount) in stacks.iter().flatten() {
                want[*way] += amount;
            }
            assert_eq!(costs_of(&all_time(&ledger)).map(Option::unwrap_or_default), want, "round {round}");
        }
    }

    /// A higher kind takes back what each cost was counted as (no agent
    /// reports a cost of two kinds today, so this holds the rule).
    #[test]
    fn a_takeover_takes_each_cost_back_from_where_it_went() {
        let mut ledger = Ledger::default();
        ledger.apply(report("s1", Kind::Turn, None, paid(Billing::Subscription, 100)), DAY);
        ledger.apply(report("s1", Kind::Turn, None, paid(Billing::Billed, 30)), DAY);
        ledger.apply(report("s2", Kind::Turn, None, paid(Billing::Subscription, 7)), DAY);
        ledger.apply(report("s1", Kind::RunTotal(RunId(0)), None, paid(Billing::Billed, 200)), DAY);
        assert_eq!(costs_of(row(&ledger, DAY, None)), [Some(200), Some(7), None]);
    }

    /// The contributions of `s1`'s USD cost.
    fn cost_contributions(ledger: &Ledger) -> &[Contribution] {
        let key = ConversationKey { agent: "agent".into(), session: "s1".into() };
        &ledger.conversations[&key].figures[&Figure::Cost(Currency::new("USD").unwrap())].contributions
    }

    /// The USD costs of the days from `first` to `last`, as a client asking
    /// for them is answered.
    fn costs_between(ledger: &Ledger, first: u32, last: u32) -> [u64; 3] {
        let span = Span { since: Some(Day::new(first)), until: Some(Day::new(last)) };
        let mut sum = [0; 3];
        let totals = ledger.query(span, Listing::Totals);
        for figures in totals.rows.iter().map(|row| &row.figures).chain(totals.more.iter().map(|more| &more.figures)) {
            for (at, costs) in [&figures.billed, &figures.subscription, &figures.cost].into_iter().enumerate() {
                sum[at] += costs.get("USD").copied().unwrap_or(0);
            }
        }
        sum
    }

    /// The first and last days of October, November and December 2026.
    const OCTOBER: (u32, u32) = (20_727, 20_757);
    const NOVEMBER: (u32, u32) = (20_758, 20_787);
    const DECEMBER: (u32, u32) = (20_788, 20_818);

    /// Past the bound, two contributions are merged only when they were
    /// paid for the same way, so no amount changes how it was.
    #[test]
    fn many_contributions_never_merge_two_ways_of_paying() {
        let mut ledger = Ledger::default();
        let run = Kind::RunTotal(RunId(0));
        let mut expected = [0u64; 3];
        for n in 0..(8 * MERGE_PAST as u32) {
            let billing = super::super::BILLINGS[n as usize % 3];
            expected[n as usize % 3] += 1;
            ledger.apply(report("s1", run, None, paid(billing, u64::from(n) + 1)), Day::new(20_000 + n));
        }
        // A day each of the last 90, and the three ways of each month before.
        assert!(cost_contributions(&ledger).len() <= KEEP_DAYS as usize + 15 * 3, "{}", cost_contributions(&ledger).len());
        assert_eq!(costs_of(&all_time(&ledger)), expected.map(Some));
        // Every contribution's row holds it: taking all back leaves nothing.
        ledger.apply(report("s1", run, None, usd(0)), Day::new(20_600));
        assert_eq!(costs_of(&all_time(&ledger)), [Some(0); 3]);
    }

    /// `agents-billing-plan`, decision 4: a conversation on two models a
    /// day, from 2026-10-15 to 2026-12-22, counts in each month what was
    /// reported in it.
    #[test]
    fn a_long_conversations_cost_stays_in_its_months() {
        let mut ledger = Ledger::default();
        let run = Kind::RunTotal(RunId(0));
        let mut total = 0;
        for day in 20_741..=20_809 {
            for model in ["a", "b"] {
                total += 1;
                ledger.apply(report("s1", run, Some(model), paid(Billing::Billed, total)), Day::new(day));
            }
        }
        let months = [OCTOBER, NOVEMBER, DECEMBER].map(|(first, last)| costs_between(&ledger, first, last)[0]);
        assert_eq!(months, [34, 60, 44]);
        // And in each day, so a period of days is exact too.
        for day in 20_741..=20_809 {
            assert_eq!(costs_between(&ledger, day, day), [2, 0, 0], "day {day}");
        }
    }

    /// A model switched again and again on one day keeps that day's cost on
    /// it, however many switches.
    #[test]
    fn many_switches_of_model_stay_on_their_day() {
        let mut ledger = Ledger::default();
        let run = Kind::RunTotal(RunId(0));
        ledger.apply(report("s1", run, Some("a"), paid(Billing::Billed, 10)), Day::new(NOVEMBER.1));
        for n in 1..=200 {
            let model = if n % 2 == 0 { "a" } else { "b" };
            ledger.apply(report("s1", run, Some(model), paid(Billing::Billed, 10 + 10 * n)), DAY);
        }
        assert_eq!(costs_between(&ledger, NOVEMBER.0, NOVEMBER.1), [10, 0, 0]);
        assert_eq!(costs_between(&ledger, DECEMBER.0, DECEMBER.1), [2000, 0, 0]);
        assert_eq!(costs_of(row(&ledger, DAY, Some("a"))), [Some(1000), None, None]);
        assert!(cost_contributions(&ledger).len() <= MERGE_PAST);
    }

    /// Today's cost never joins the last one paid for the same way when
    /// that is months back.
    #[test]
    fn a_cost_never_joins_one_of_months_before() {
        let mut ledger = Ledger::default();
        let run = Kind::RunTotal(RunId(0));
        ledger.apply(report("s1", run, Some("a"), paid(Billing::Subscription, 100)), Day::new(20_762));
        let mut total = 100;
        for n in 0..63 {
            total += 1;
            let model = if n % 2 == 0 { "a" } else { "b" };
            ledger.apply(report("s1", run, Some(model), paid(Billing::Billed, total)), Day::new(20_790));
        }
        ledger.apply(report("s1", run, Some("a"), paid(Billing::Subscription, total + 5000)), DAY);
        assert_eq!(costs_between(&ledger, DAY.number(), DAY.number()), [0, 5000, 0]);
        assert_eq!(costs_between(&ledger, NOVEMBER.0, NOVEMBER.1), [0, 100, 0]);
        assert_eq!(costs_between(&ledger, DECEMBER.0, DECEMBER.1), [63, 5000, 0]);
    }

    /// Random reports over 220 days, of three models paid for three ways,
    /// saved and loaded on the way, against a plain count: each of the last
    /// 90 days, each month, each model and the all-time totals are exact,
    /// and a total that falls to nothing leaves nothing.
    #[test]
    fn a_long_conversation_is_exact_by_day_month_and_model() {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut below = move |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        for round in 0..6 {
            let mut ledger = Ledger::default();
            let run = Kind::RunTotal(RunId(0));
            let mut want: BTreeMap<(u32, u64, usize), u64> = BTreeMap::new();
            let (first, mut day, mut total) = (20_590u32, 20_590u32, 0);
            while day < DAY.number() {
                day += u32::from(below(3) == 0);
                let (model, way, gain) = (below(3), below(3) as usize, below(50) + 1);
                total += gain;
                *want.entry((day, model, way)).or_default() += gain;
                let billing = super::super::BILLINGS[way];
                ledger.apply(report("s1", run, Some(&format!("m{model}")), paid(billing, total)), Day::new(day));
                if below(40) == 0 {
                    ledger = super::super::file::decode(&super::super::file::encode(&ledger).unwrap()).unwrap();
                }
            }
            let wanted = |holds: &dyn Fn(u32, u64) -> bool| {
                let mut sum = [0; 3];
                for ((_, _, way), gain) in want.iter().filter(|((day, model, _), _)| holds(*day, *model)) {
                    sum[*way] += gain;
                }
                sum
            };
            for of in day - (KEEP_DAYS - 1)..=day {
                assert_eq!(costs_between(&ledger, of, of), wanted(&|day, _| day == of), "round {round}, day {of}");
            }
            let mut month = YearMonth::of(Day::new(first));
            while month.first_day().number() <= day {
                let (from, to) = (month.first_day().number(), month.last_day().number());
                assert_eq!(costs_between(&ledger, from, to), wanted(&|day, _| (from..=to).contains(&day)), "round {round}, {month:?}");
                month = YearMonth::of(Day::new(to + 1));
            }
            for model in 0..3 {
                let name = Some(format!("m{model}"));
                let mut sum = Figures::default();
                for (_, row) in ledger.rows.iter().filter(|(key, _)| key.model == name) {
                    sum.merge(&row.figures);
                }
                assert_eq!(costs_of(&sum).map(Option::unwrap_or_default), wanted(&|_, of| of == model), "round {round}, {name:?}");
            }
            assert_eq!(costs_of(&all_time(&ledger)).map(Option::unwrap_or_default), wanted(&|_, _| true));
            let spent: Vec<u64> = ledger.conversation_cost("agent", "s1").iter().map(|cost| cost.nano.get()).collect();
            assert_eq!(spent, wanted(&|_, _| true), "the conversation's own total, round {round}");
            ledger.apply(report("s1", run, None, usd(0)), Day::new(day));
            assert_eq!(costs_of(&all_time(&ledger)).map(Option::unwrap_or_default), [0; 3]);
        }
    }

    /// Past the most a figure may remember, all of them of recent days: a
    /// day's amount joins an earlier day of its month, so the months, the
    /// ways of paying and the totals stay exact.
    #[test]
    fn past_the_most_contributions_months_stay_exact() {
        let mut ledger = Ledger::default();
        let run = Kind::RunTotal(RunId(0));
        let mut total = 0;
        for day in OCTOBER.0..=DAY.number() {
            for model in 0..12 {
                total += 1;
                let billing = super::super::BILLINGS[model % 3];
                ledger.apply(report("s1", run, Some(&format!("m{model}")), paid(billing, total)), Day::new(day));
            }
        }
        assert_eq!(cost_contributions(&ledger).len(), MAX_CONTRIBUTIONS);
        for (first, last, days) in [(OCTOBER.0, OCTOBER.1, 31), (NOVEMBER.0, NOVEMBER.1, 30), (DECEMBER.0, DECEMBER.1, 13)] {
            assert_eq!(costs_between(&ledger, first, last), [days * 4; 3], "from {first}");
        }
        assert_eq!(costs_between(&ledger, DAY.number(), DAY.number()), [4; 3], "the newest day is the last to go");
        // More models than that in one month: they share a row of it.
        for model in 0..2 * MAX_CONTRIBUTIONS {
            total += 1;
            ledger.apply(report("s1", run, Some(&format!("n{model}")), paid(Billing::Billed, total)), DAY);
        }
        assert_eq!(cost_contributions(&ledger).len(), MAX_CONTRIBUTIONS);
        assert_eq!(costs_between(&ledger, NOVEMBER.0, NOVEMBER.1), [30 * 4; 3]);
        assert_eq!(costs_between(&ledger, DECEMBER.0, DECEMBER.1), [13 * 4 + 2 * MAX_CONTRIBUTIONS as u64, 13 * 4, 13 * 4]);
        ledger.apply(report("s1", run, None, usd(0)), DAY);
        assert_eq!(costs_of(&all_time(&ledger)), [Some(0); 3]);
    }

    /// A contribution of a day not yet merged joins its month's merged row,
    /// and one from before months joins only its like.
    #[test]
    fn old_contributions_merge_by_month_across_pruning() {
        let made = |day, model: &str, amount| Contribution { day, model: Some(model.into()), billing: Billing::Billed, run: None, amount };
        let july = DayKey::Month(YearMonth::new(2026, 7).unwrap());
        let mut contributions = vec![made(DayKey::Before, "a", 1), made(july, "a", 1), made(DayKey::Day(Day::new(20_660)), "a", 1)];
        assert_eq!(to_merge(&contributions, DAY), None, "few enough to keep");
        // Recent days, each its own.
        contributions.extend((0..MERGE_PAST as u32).map(|n| made(DayKey::Day(DAY.minus(n)), "a", 1)));
        assert_eq!(to_merge(&contributions, DAY), Some((1, 2)));
        contributions.remove(2);
        assert_eq!(to_merge(&contributions, DAY), None, "nothing of the last 90 days merges");
        contributions[1].day = DayKey::Before;
        assert_eq!(to_merge(&contributions, DAY), Some((0, 1)));
    }

    /// `agents-billing-plan`, decision 7: the last report of each profile's
    /// agent, bounded as the limits are.
    #[test]
    fn a_plan_is_kept_per_profile_and_agent_and_bounded() {
        let mut ledger = Ledger::default();
        let plan = |agent: &str, label: &str, at| {
            UsageReport::Plan(PlanReport {
                profile: Some("Claude".into()),
                agent: agent.into(),
                billing: Billing::Subscription,
                label: Some(label.into()),
                plan: Some("max".into()),
                reported_at: at,
            })
        };
        assert_eq!(ledger.apply(plan("claude", "Claude Max", 1), DAY), Applied::Changed);
        assert_eq!(ledger.apply(plan("claude", "Claude Max", 1), DAY), Applied::Unchanged);
        assert_eq!(ledger.apply(plan("claude", &"é".repeat(1000), 2), DAY), Applied::Changed);
        let key = LimitsKey { profile: Some("Claude".into()), agent: "claude".into() };
        let kept = &ledger.plans[&key];
        assert_eq!((ledger.plans.len(), kept.reported_at), (1, 2));
        assert!(kept.label.as_ref().is_some_and(|label| label.len() <= super::super::MAX_TEXT));
        for n in 0..MAX_PLANS as u64 {
            ledger.apply(plan(&format!("agent-{n}"), "x", 100 + n), DAY);
        }
        assert_eq!(ledger.plans.len(), MAX_PLANS);
        assert!(!ledger.plans.contains_key(&key), "the oldest report goes");
    }

    #[test]
    fn a_followed_conversation_keeps_its_newest_title_and_its_first_day() {
        let mut ledger = Ledger::default();
        assert_eq!(ledger.name_conversation("agent", "s1", Some("Early")), Applied::Unchanged, "not followed yet");
        ledger.apply(report("s1", Kind::Turn, None, turn()), DAY);
        ledger.apply(report("s1", Kind::Turn, None, turn()), Day::new(20_802));
        assert_eq!(ledger.name_conversation("agent", "s1", Some("Fix the parser")), Applied::Changed);
        for same in [Some("Fix the parser"), Some("  "), None] {
            assert_eq!(ledger.name_conversation("agent", "s1", same), Applied::Unchanged, "{same:?}");
        }
        let key = ConversationKey { agent: "agent".into(), session: "s1".into() };
        let kept = &ledger.conversations[&key];
        assert_eq!((kept.title.as_deref(), kept.first_day, kept.last_day), (Some("Fix the parser"), DAY, Day::new(20_802)));
    }

    /// Spec "A continued conversation": the conversation keeps its first
    /// profile, and its first turn counts once.
    #[test]
    fn a_continue_under_another_profile_keeps_the_first() {
        let mut ledger = Ledger::default();
        ledger.apply(report("s1", Kind::Turn, None, turn()), DAY);
        let UsageReport::Figures(mut later) = report("s1", Kind::Turn, None, turn()) else { unreachable!() };
        later.profile = Some("Renamed".into());
        later.origin = Origin::Continued;
        ledger.apply(UsageReport::Figures(later), DAY);
        assert_eq!(row(&ledger, DAY, None).turns, Some(2));
        assert_eq!(ledger.rows.len(), 1);
    }

    /// Per-model records replace each model's own value.
    #[test]
    fn per_model_records_replace_their_own_model() {
        let mut ledger = Ledger::default();
        let records = |model, requests| {
            let UsageReport::Figures(mut report) =
                report("s1", Kind::Records, Some(model), Figures { requests: Some(requests), ..Default::default() })
            else {
                unreachable!()
            };
            report.scope = Scope::ThisModel;
            UsageReport::Figures(report)
        };
        ledger.apply(records("sonnet", 3), DAY);
        ledger.apply(records("haiku", 2), DAY);
        ledger.apply(records("sonnet", 5), DAY);
        assert_eq!(row(&ledger, DAY, Some("sonnet")).requests, Some(5));
        assert_eq!(row(&ledger, DAY, Some("haiku")).requests, Some(2));
        // A fall of one model's value takes back only its own.
        ledger.apply(records("haiku", 1), DAY);
        assert_eq!(row(&ledger, DAY, Some("sonnet")).requests, Some(5));
        assert_eq!(row(&ledger, DAY, Some("haiku")).requests, Some(1));
    }

    /// A whole-conversation total counts on the model of the report, and a
    /// change of model goes to the new one.
    #[test]
    fn a_whole_total_goes_to_the_reports_model() {
        let mut ledger = Ledger::default();
        let run = Kind::RunTotal(RunId(0));
        ledger.apply(report("s1", run, Some("a"), usd(10)), DAY);
        ledger.apply(report("s1", run, Some("b"), usd(15)), DAY);
        assert_eq!(usd_of(row(&ledger, DAY, Some("a"))), Some(10));
        assert_eq!(usd_of(row(&ledger, DAY, Some("b"))), Some(5));
    }

    #[test]
    fn many_contributions_merge_the_old_ones_by_month_and_keep_the_total() {
        let mut ledger = Ledger::default();
        // 2026-04-14 to 2026-08-11: the last 90 days, and 30 before.
        for day in 0..KEEP_DAYS + 30 {
            ledger.apply(report("s1", Kind::Turn, None, tokens(1, 0)), Day::new(20_557 + day));
        }
        let key = ConversationKey { agent: "agent".into(), session: "s1".into() };
        let owned = &ledger.conversations[&key].figures[&Figure::Input];
        // April's 17 days and May's first 13, then a day each.
        assert_eq!(owned.contributions.len(), 2 + KEEP_DAYS as usize);
        assert_eq!(owned.contributions.iter().map(|made| made.amount).take(3).collect::<Vec<_>>(), [17, 13, 1]);
        assert_eq!(all_time(&ledger).input, Some(u64::from(KEEP_DAYS) + 30));
        // Each contribution's row holds it: a takeover leaves nothing.
        ledger.apply(report("s1", Kind::ConversationTotal, None, tokens(3, 0)), Day::new(20_700));
        assert_eq!(all_time(&ledger).input, Some(3));
        assert!(ledger.rows.values().all(|row| row.figures.input.is_none_or(|input| input <= 3)));
    }

    #[test]
    fn the_newest_runs_are_remembered() {
        let mut ledger = Ledger::default();
        for run in 0..(MAX_RUNS as u64 + 3) {
            ledger.apply(report("s1", Kind::RunTotal(RunId(run)), None, usd(1)), DAY);
        }
        let key = ConversationKey { agent: "agent".into(), session: "s1".into() };
        let owned = &ledger.conversations[&key].figures[&Figure::Cost(Currency::new("USD").unwrap())];
        assert_eq!(owned.last.len(), MAX_RUNS);
        assert!(owned.last.keys().all(|key| key.run >= Some(RunId(3))));
    }

    /// Spec "Claude's windows": kept as reported, with the report's time.
    #[test]
    fn limits_are_kept_as_reported_and_bounded() {
        let mut ledger = Ledger::default();
        let limits = |agent: &str, value: serde_json::Value, at| {
            UsageReport::Limits(LimitsReport {
                profile: Some("Claude".into()),
                agent: agent.into(),
                source: LimitSource::Claude,
                value,
                reported_at: at,
            })
        };
        let window = serde_json::json!({"rateLimitType": "five_hour", "utilization": 0.42, "resetsAt": 1_765_010_000});
        assert_eq!(ledger.apply(limits("claude", window.clone(), 10), DAY), Applied::Changed);
        assert_eq!(ledger.apply(limits("claude", window.clone(), 10), DAY), Applied::Unchanged);
        let key = LimitsKey { profile: Some("Claude".into()), agent: "claude".into() };
        assert_eq!(ledger.limits[&key].value, window);
        // A value past the bound isn't kept; the last stays.
        let huge = serde_json::json!({"x": "y".repeat(MAX_LIMITS_VALUE)});
        assert!(matches!(ledger.apply(limits("claude", huge, 11), DAY), Applied::Refused(Refusal::LimitsTooLarge { .. })));
        assert_eq!((ledger.limits[&key].value.clone(), ledger.limits[&key].reported_at), (window.clone(), 10));
        // Past the count, the oldest report goes.
        for n in 0..MAX_LIMITS as u64 {
            ledger.apply(limits(&format!("agent-{n}"), window.clone(), 100 + n), DAY);
        }
        assert_eq!(ledger.limits.len(), MAX_LIMITS);
        assert!(!ledger.limits.contains_key(&key));
    }

    /// `agents-quota-status`, decision 6: a quota snapshot is kept per
    /// profile's agent, within its own bound; the latest report stands
    /// whatever its source, since only a process that doesn't offer quota
    /// reports a fallback (the user's decision of 2026-12-19: no rule in
    /// the ledger keeps a snapshot over a later fallback).
    #[test]
    fn a_quota_snapshot_is_kept_and_a_later_fallback_replaces_it() {
        let mut ledger = Ledger::default();
        let report = |source, value: serde_json::Value, at| {
            UsageReport::Limits(LimitsReport {
                profile: Some("Claude".into()),
                agent: "claude".into(),
                source,
                value,
                reported_at: at,
            })
        };
        let key = LimitsKey { profile: Some("Claude".into()), agent: "claude".into() };
        let fallback = serde_json::json!({"status": "allowed"});
        assert_eq!(ledger.apply(report(LimitSource::Claude, fallback.clone(), 5), DAY), Applied::Changed);
        // The snapshot replaces the fallback.
        let snapshot = serde_json::json!({"source": "acp", "observed_at": 10, "pools": [{"id": "plan"}]});
        assert_eq!(ledger.apply(report(LimitSource::Quota, snapshot.clone(), 10), DAY), Applied::Changed);
        assert_eq!(ledger.limits[&key].source, LimitSource::Quota);
        // A fallback after it (an adapter that no longer offers quota)
        // replaces it, and a snapshot after that replaces the fallback.
        assert_eq!(ledger.apply(report(LimitSource::Claude, fallback, 11), DAY), Applied::Changed);
        assert_eq!((ledger.limits[&key].source, ledger.limits[&key].reported_at), (LimitSource::Claude, 11));
        assert_eq!(ledger.apply(report(LimitSource::Quota, snapshot, 12), DAY), Applied::Changed);
        assert_eq!(ledger.limits[&key].source, LimitSource::Quota);
        // A snapshot over 4 KiB but within its bound is kept.
        let large = serde_json::json!({"source": "acp", "pools": [{"id": "x".repeat(8 * 1024)}]});
        assert_eq!(ledger.apply(report(LimitSource::Quota, large.clone(), 12), DAY), Applied::Changed);
        assert_eq!(ledger.limits[&key].value, large);
        // One past its bound isn't; the last stays.
        let huge = serde_json::json!({"x": "y".repeat(LimitSource::Quota.max_value())});
        assert!(matches!(
            ledger.apply(report(LimitSource::Quota, huge, 13), DAY),
            Applied::Refused(Refusal::LimitsTooLarge { max, .. }) if max == LimitSource::Quota.max_value()
        ));
        assert_eq!(ledger.limits[&key].reported_at, 12);
        // Another profile's fallback is its own.
        let other = UsageReport::Limits(LimitsReport {
            profile: Some("Other".into()),
            agent: "claude".into(),
            source: LimitSource::Claude,
            value: serde_json::json!({}),
            reported_at: 14,
        });
        assert_eq!(ledger.apply(other, DAY), Applied::Changed);
    }

    #[test]
    fn idle_conversations_retire_and_a_continue_then_counts_only_the_gain() {
        let mut ledger = Ledger::default();
        ledger.apply(report("old", Kind::ConversationTotal, None, tokens(100, 0)), DAY);
        ledger.apply(report("new", Kind::Turn, None, turn()), DAY.minus(10));
        let later = Day::new(DAY.number() + KEEP_DAYS);
        ledger.apply(report("other", Kind::Turn, None, turn()), later);
        let sessions: Vec<&str> = ledger.conversations.keys().map(|key| key.session.as_str()).collect();
        assert_eq!(sessions, ["other"]);
        assert_eq!(all_time(&ledger).input, Some(100));
        // Continued, it is a continue the ledger doesn't know.
        let UsageReport::Figures(mut again) = report("old", Kind::ConversationTotal, None, tokens(130, 0)) else {
            unreachable!()
        };
        again.origin = Origin::Continued;
        ledger.apply(UsageReport::Figures(again), later);
        ledger.apply(report("old", Kind::ConversationTotal, None, tokens(150, 0)), later);
        assert_eq!(all_time(&ledger).input, Some(120));
    }

    /// Spec "Idle for months": a conversation a session still runs goes on
    /// from its last totals, whatever kind they are, however long it was
    /// idle.
    #[test]
    fn a_conversation_a_session_runs_never_retires() {
        let later = Day::new(DAY.number() + KEEP_DAYS + 30);
        let run = Kind::RunTotal(RunId(0));
        let start = || {
            let mut ledger = Ledger::default();
            ledger.apply(report("s1", run, None, usd(300)), DAY);
            ledger.apply(report("s2", Kind::ConversationTotal, None, tokens(40, 0)), DAY);
            ledger.apply(report("s3", Kind::Records, None, Figures { requests: Some(7), ..Default::default() }), DAY);
            ledger.apply(report("gone", Kind::Turn, None, turn()), DAY);
            ledger
        };
        let go_on = |ledger: &mut Ledger| {
            ledger.apply(report("s1", run, None, usd(310)), later);
            ledger.apply(report("s2", Kind::ConversationTotal, None, tokens(45, 0)), later);
            ledger.apply(report("s3", Kind::Records, None, Figures { requests: Some(9), ..Default::default() }), later);
            let all = all_time(ledger);
            assert_eq!((usd_of(&all), all.input, all.requests), (Some(310), Some(45), Some(9)));
            assert_eq!(usd_of(row(ledger, later, None)), Some(10));
        };
        let sessions = |ledger: &Ledger| ledger.conversations.keys().map(|key| key.session.clone()).collect::<Vec<_>>();
        let held = || Some(vec![("agent", "s1"), ("agent", "s2"), ("agent", "s3")]);
        let mut ledger = start();
        ledger.hold(held());
        go_on(&mut ledger);
        assert_eq!(sessions(&ledger), ["s1", "s2", "s3"]);
        // After a restart of the core, while a session is being adopted:
        // nothing retires until each one's conversation is known.
        let mut again = super::super::file::decode(&super::super::file::encode(&start()).unwrap()).unwrap();
        again.hold(None);
        again.apply(report("other", Kind::Turn, None, turn()), later);
        assert_eq!(sessions(&again), ["gone", "other", "s1", "s2", "s3"]);
        again.hold(held());
        go_on(&mut again);
        assert_eq!(sessions(&again), ["other", "s1", "s2", "s3"]);
    }

    #[test]
    fn past_the_conversation_bound_one_a_session_runs_stays() {
        let mut ledger = Ledger::default();
        ledger.apply(report("idle-1", Kind::Turn, None, turn()), DAY.minus(60));
        ledger.apply(report("idle-2", Kind::Turn, None, turn()), DAY.minus(59));
        ledger.hold(Some(vec![("agent", "idle-1")]));
        for n in 0..MAX_CONVERSATIONS {
            ledger.apply(report(&format!("s{n}"), Kind::Turn, None, turn()), DAY);
        }
        assert_eq!(ledger.conversations.len(), MAX_CONVERSATIONS);
        let idle: Vec<_> = ledger.conversations.keys().filter(|key| key.session.starts_with("idle")).collect();
        assert_eq!(idle, [&ConversationKey { agent: "agent".into(), session: "idle-1".into() }]);
    }

    #[test]
    fn past_the_conversation_bound_the_idlest_retire() {
        let mut ledger = Ledger::default();
        ledger.apply(report("idle-1", Kind::Turn, None, turn()), DAY.minus(60));
        ledger.apply(report("idle-2", Kind::Turn, None, turn()), DAY.minus(61));
        for n in 0..MAX_CONVERSATIONS {
            ledger.apply(report(&format!("s{n}"), Kind::Turn, None, turn()), DAY.minus(10 + (n % 40) as u32));
        }
        assert_eq!(ledger.conversations.len(), MAX_CONVERSATIONS);
        assert!(ledger.conversations.keys().all(|key| !key.session.starts_with("idle")));
        assert_eq!(all_time(&ledger).turns, Some(MAX_CONVERSATIONS as u64 + 2));
    }

    /// Spec "Old days merged": past the row bound, only days before the
    /// last 90 merge, and the all-time totals are unchanged.
    #[test]
    fn past_the_row_bound_old_days_merge_and_recent_ones_never() {
        let mut ledger = Ledger::default();
        let today = DAY;
        // Rows enough to pass the bound: models across old and recent days.
        let per_day = 100;
        for day in 0..(MAX_ROWS / per_day + 5) as u32 {
            for model in 0..per_day {
                let row = RowKey {
                    day: DayKey::Day(today.minus(day)),
                    profile: Some("Claude".into()),
                    agent: "agent".into(),
                    model: Some(format!("m{model}")),
                };
                ledger.rows.insert(row, Row { title: None, figures: tokens(1, 1) });
            }
        }
        let before = all_time(&ledger);
        ledger.apply(report("s1", Kind::Turn, Some("m0"), tokens(0, 0)), today);
        assert!(ledger.rows.len() <= MAX_ROWS, "{}", ledger.rows.len());
        assert_eq!(all_time(&ledger), Figures { turns: None, ..before.clone() });
        let first_kept = today.minus(KEEP_DAYS - 1);
        for day in 0..KEEP_DAYS {
            let key = RowKey {
                day: DayKey::Day(today.minus(day)),
                profile: Some("Claude".into()),
                agent: "agent".into(),
                model: Some("m1".into()),
            };
            assert!(ledger.rows.contains_key(&key), "day {day} merged");
        }
        // One row per month and model, each a month before the kept days,
        // and none dated before them all.
        let months: Vec<&RowKey> = ledger.rows.keys().filter(|key| matches!(key.day, DayKey::Month(_))).collect();
        assert!(!months.is_empty());
        assert!(ledger.rows.keys().all(|key| match key.day {
            DayKey::Day(day) => day >= first_kept || ledger.rows.len() <= MAX_ROWS,
            DayKey::Month(month) => month.first_day() < first_kept,
            DayKey::Before => false,
        }));
        assert!(!ledger.over_bound());
    }

    /// `agents-billing-plan` specs "Old days merged" and "Rows merged
    /// before months": a month's days in one row, how each cost was paid
    /// for kept, and a row an older build merged left as it was.
    #[test]
    fn old_days_merge_into_their_months() {
        let mut ledger = Ledger::default();
        // 2026-07-30 and -31, then 2026-08-01: more than 90 days before.
        let today = Day::new(20_800);
        let july = Day::new(20_664);
        ledger.apply(report("s1", Kind::Turn, None, tokens(1, 0)), july);
        ledger.apply(report("s1", Kind::Turn, None, tokens(2, 0)), Day::new(20_665));
        ledger.apply(report("s1", Kind::RunTotal(RunId(0)), None, paid(Billing::Billed, 5)), july);
        ledger.apply(report("s1", Kind::RunTotal(RunId(0)), None, paid(Billing::Subscription, 9)), Day::new(20_665));
        ledger.apply(report("s1", Kind::Turn, None, tokens(4, 0)), Day::new(20_666));
        let at = |day| RowKey { day, profile: Some("Claude".into()), agent: "agent".into(), model: None };
        ledger.rows.insert(at(DayKey::Before), Row { title: None, figures: tokens(8, 0) });
        for model in 0..=MAX_ROWS {
            let key = RowKey { model: Some(format!("m{model}")), ..at(DayKey::Day(today)) };
            ledger.rows.insert(key, Row::default());
        }
        let before = all_time(&ledger);
        ledger.merge_old_days(today);
        assert_eq!(all_time(&ledger), before);
        let month = |year, month| at(DayKey::Month(YearMonth::new(year, month).unwrap()));
        let merged = &ledger.rows[&month(2026, 7)].figures;
        assert_eq!((merged.input, costs_of(merged)), (Some(3), [Some(5), Some(4), None]));
        assert_eq!(ledger.rows[&month(2026, 8)].figures.input, Some(4));
        assert_eq!(ledger.rows[&at(DayKey::Before)].figures.input, Some(8), "it can't be split");
        // A later total still finds what the merged days hold.
        ledger.apply(report("s1", Kind::ConversationTotal, None, tokens(6, 0)), today);
        assert_eq!(all_time(&ledger).input, Some(8 + 6));
    }

    /// More recent rows than the bound: nothing is dropped, and the ledger
    /// says it is over.
    #[test]
    fn recent_rows_past_the_bound_stay() {
        let mut ledger = Ledger::default();
        for model in 0..=MAX_ROWS {
            let key = RowKey {
                day: DayKey::Day(DAY),
                profile: None,
                agent: "agent".into(),
                model: Some(format!("m{model}")),
            };
            ledger.rows.insert(key, Row { title: None, figures: tokens(1, 0) });
        }
        ledger.apply(report("s1", Kind::Turn, None, turn()), DAY);
        assert!(ledger.over_bound());
        assert_eq!(all_time(&ledger).input, Some(MAX_ROWS as u64 + 1));
    }

    /// A contribution to a merged day follows it to its month's row, so a
    /// fall still finds it.
    #[test]
    fn a_merged_days_contributions_follow_it() {
        let mut ledger = Ledger::default();
        let old = DAY.minus(KEEP_DAYS + 5);
        ledger.apply(report("s1", Kind::ConversationTotal, None, tokens(100, 0)), old);
        ledger.checked = Some(DAY);
        for model in 0..=MAX_ROWS {
            let key = RowKey {
                day: DayKey::Day(DAY),
                profile: None,
                agent: "x".into(),
                model: Some(format!("m{model}")),
            };
            ledger.rows.insert(key, Row::default());
        }
        let key = ConversationKey { agent: "agent".into(), session: "s1".into() };
        ledger.conversations.get_mut(&key).unwrap().last_day = DAY;
        ledger.merge_old_days(DAY);
        let owned = &ledger.conversations[&key].figures[&Figure::Input];
        assert_eq!(owned.contributions[0].day, DayKey::Month(YearMonth::of(old)));
        ledger.apply(report("s1", Kind::ConversationTotal, None, tokens(60, 0)), DAY);
        assert_eq!(all_time(&ledger).input, Some(60));
    }

    #[test]
    fn long_texts_are_kept_bounded() {
        let mut ledger = Ledger::default();
        let UsageReport::Figures(mut long) = report("s1", Kind::Turn, Some(&"m".repeat(1000)), turn()) else {
            unreachable!()
        };
        long.conversation.agent = "a".repeat(1000);
        long.profile = Some("p".repeat(1000));
        long.conversation.title = Some("t\n".repeat(1000));
        ledger.apply(UsageReport::Figures(long), DAY);
        let (key, row) = ledger.rows.iter().next().unwrap();
        assert!(key.agent.len() <= super::super::MAX_TEXT);
        assert!(key.model.as_ref().is_some_and(|model| model.len() <= super::super::MAX_TEXT));
        assert!(row.title.as_ref().is_some_and(|title| title.len() <= super::super::MAX_TEXT && !title.contains('\n')));
    }
}
