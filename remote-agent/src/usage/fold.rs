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

use std::collections::BTreeMap;

use brindle_remote_protocol::serde_json;

use super::{
    Day, DayKey, Figure, Figures, FiguresReport, Kind, LimitSource, LimitsReport, Origin, RowKey, RunId,
    Scope, UsageReport, bounded,
};

/// The most rows the ledger keeps before merging the oldest days (design
/// decision 9).
pub const MAX_ROWS: usize = 20_000;

/// The most conversations the ledger follows; past it, the longest idle is
/// retired.
pub const MAX_CONVERSATIONS: usize = 4096;

/// The most `(profile, agent)` limits kept; past it, the oldest report
/// goes.
pub const MAX_LIMITS: usize = 256;

/// The longest limits value kept, encoded, in bytes (as the reader's
/// `MAX_FILES_ENTRY`).
pub const MAX_LIMITS_VALUE: usize = 4 * 1024;

/// The days kept apart however many rows there are, today included; also
/// how long an idle conversation is followed.
pub const KEEP_DAYS: u32 = 90;

/// The most contributions a figure of a conversation remembers; past it,
/// the two oldest are merged.
pub const MAX_CONTRIBUTIONS: usize = 64;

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
    /// The day the idle conversations were last retired; not kept in the
    /// file, so a loaded ledger retires at its first report.
    pub(super) checked: Option<Day>,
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
    /// Its first report came from a continue the ledger didn't know.
    pub(super) adopted: bool,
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
    pub(super) amount: u64,
}

/// A profile's agent, whose limits are kept.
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

    /// Folds `report` into the ledger on UTC day `day`, the day the shell
    /// read from the wall clock as it applied it.
    pub fn apply(&mut self, report: UsageReport, day: Day) -> Applied {
        let applied = match report {
            UsageReport::Figures(report) => self.apply_figures(report, day),
            UsageReport::Limits(report) => self.apply_limits(report),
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
        let FiguresReport { conversation, profile, origin, model, scope, kind, figures } = report;
        let key = ConversationKey {
            agent: bounded(&conversation.agent),
            session: bounded(&conversation.session),
        };
        let title = conversation.title.as_deref().map(bounded);
        let model = model.as_deref().map(bounded);
        let mut entry = self.conversations.remove(&key).unwrap_or_else(|| Conversation {
            profile: profile.as_deref().map(bounded),
            adopted: origin == Origin::Continued,
            last_day: day,
            figures: BTreeMap::new(),
        });
        entry.last_day = entry.last_day.max(day);
        let adopted = entry.adopted;
        let place = Place { profile: &entry.profile, agent: &key.agent };
        let scoped = match scope {
            Scope::Whole => None,
            Scope::ThisModel => model.clone(),
        };
        let incoming = Owner::of(kind);
        for (figure, value) in figures.entries() {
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
                    row.figures.add(&figure, amount);
                    contribute(&mut self.rows, &place, &figure, owned, DayKey::Day(day), &model, amount);
                }
                Delta::Fall(amount) => {
                    let only = match scope {
                        Scope::Whole => None,
                        Scope::ThisModel => Some(&model),
                    };
                    take_back_newest(&mut self.rows, &place, &figure, owned, amount, only);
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

    /// Retires idle conversations once a day and past
    /// [`MAX_CONVERSATIONS`], and merges old days past [`MAX_ROWS`].
    fn keep_bounds(&mut self, today: Day) {
        if self.checked != Some(today) || self.conversations.len() > MAX_CONVERSATIONS {
            self.retire(today);
            self.checked = Some(today);
        }
        if self.rows.len() > MAX_ROWS {
            self.merge_old_days(today);
        }
    }

    /// Stops following the conversations idle for [`KEEP_DAYS`], and past
    /// [`MAX_CONVERSATIONS`] the longest idle. Their rows keep their
    /// figures; a later continue of one is a continue the ledger doesn't
    /// know, so nothing is counted twice.
    pub(super) fn retire(&mut self, today: Day) {
        self.conversations
            .retain(|_, conversation| today.number().saturating_sub(conversation.last_day.number()) < KEEP_DAYS);
        while self.conversations.len() > MAX_CONVERSATIONS {
            let idlest = self
                .conversations
                .iter()
                .min_by_key(|(_, conversation)| conversation.last_day)
                .map(|(key, _)| key.clone());
            match idlest {
                Some(key) => self.conversations.remove(&key),
                None => break,
            };
        }
    }

    /// Merges the rows of the days before the last [`KEEP_DAYS`], oldest
    /// first, into one `Before` row per profile, agent and model until the
    /// rows are within [`MAX_ROWS`]: the all-time totals are unchanged and
    /// no day of the last 90 is touched.
    pub(super) fn merge_old_days(&mut self, today: Day) {
        let first_kept = today.minus(KEEP_DAYS - 1);
        let mut old_days: Vec<Day> = self
            .rows
            .keys()
            .filter_map(|key| match key.day {
                DayKey::Day(day) if day < first_kept => Some(day),
                DayKey::Day(_) | DayKey::Before => None,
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
            for key in keys {
                let Some(row) = self.rows.remove(&key) else {
                    continue;
                };
                let before = self.rows.entry(RowKey { day: DayKey::Before, ..key }).or_default();
                before.figures.merge(&row.figures);
                if row.title.is_some() {
                    before.title = row.title;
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
                    if matches!(contribution.day, DayKey::Day(day) if day <= through) {
                        contribution.day = DayKey::Before;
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
            row.figures.take(figure, contribution.amount);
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

/// Records that `amount` went to `day`'s row of `model`, beside the newest
/// contribution when it is the same row; past [`MAX_CONTRIBUTIONS`], the
/// two oldest are merged into the older's row, the newer's amount moved
/// there, so every contribution names the row that holds it.
fn contribute(
    rows: &mut BTreeMap<RowKey, Row>,
    place: &Place<'_>,
    figure: &Figure,
    owned: &mut Owned,
    day: DayKey,
    model: &Option<String>,
    amount: u64,
) {
    if amount == 0 {
        return;
    }
    match owned.contributions.last_mut() {
        Some(newest) if newest.day == day && newest.model == *model => {
            newest.amount = newest.amount.saturating_add(amount);
        }
        Some(_) | None => owned.contributions.push(Contribution { day, model: model.clone(), amount }),
    }
    if owned.contributions.len() > MAX_CONTRIBUTIONS {
        let newer = owned.contributions.remove(1);
        let older = &mut owned.contributions[0];
        if (newer.day, &newer.model) != (older.day, &older.model) {
            if let Some(row) = rows.get_mut(&place.row(newer.day, &newer.model)) {
                row.figures.take(figure, newer.amount);
            }
            rows.entry(place.row(older.day, &older.model)).or_default().figures.add(figure, newer.amount);
        }
        older.amount = older.amount.saturating_add(newer.amount);
    }
}

/// Takes `amount` back from the newest contributions first (of `only`'s
/// model when given), so a total that falls lowers the count by as much.
fn take_back_newest(
    rows: &mut BTreeMap<RowKey, Row>,
    place: &Place<'_>,
    figure: &Figure,
    owned: &mut Owned,
    mut amount: u64,
    only: Option<&Option<String>>,
) {
    for contribution in owned.contributions.iter_mut().rev() {
        if amount == 0 {
            break;
        }
        if only.is_some_and(|model| *model != contribution.model) {
            continue;
        }
        let taken = amount.min(contribution.amount);
        contribution.amount -= taken;
        amount -= taken;
        if let Some(row) = rows.get_mut(&place.row(contribution.day, &contribution.model)) {
            row.figures.take(figure, taken);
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
    use super::super::{ConversationRef, Currency, Nano};
    use super::*;

    pub(in super::super) const DAY: Day = Day::new(20_800);

    pub(in super::super) fn conversation(agent: &str, session: &str) -> ConversationRef {
        ConversationRef { agent: agent.into(), title: None, session: session.into() }
    }

    /// A report of `figures` for `agent`'s conversation `session` under
    /// profile `Claude`, of `kind`, on model `model`.
    pub(in super::super) fn report(session: &str, kind: Kind, model: Option<&str>, figures: Figures) -> UsageReport {
        UsageReport::Figures(FiguresReport {
            conversation: conversation("agent", session),
            profile: Some("Claude".into()),
            origin: Origin::New,
            model: model.map(str::to_string),
            scope: Scope::Whole,
            kind,
            figures,
        })
    }

    pub(in super::super) fn tokens(input: u64, output: u64) -> Figures {
        Figures { input: Some(input), output: Some(output), ..Default::default() }
    }

    pub(in super::super) fn usd(nano: u64) -> Figures {
        Figures { cost: BTreeMap::from([(Currency::new("USD").unwrap(), Nano::new(nano))]), ..Default::default() }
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
        figures.get(&Figure::Cost(Currency::new("USD").unwrap()))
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
        let eur = Figures { cost: BTreeMap::from([(Currency::new("EUR").unwrap(), Nano::new(7))]), ..Default::default() };
        ledger.apply(report("s1", Kind::RunTotal(RunId(0)), None, usd(5)), DAY);
        ledger.apply(report("s2", Kind::RunTotal(RunId(1)), None, eur), DAY);
        let figures = row(&ledger, DAY, None);
        assert_eq!(figures.cost.len(), 2);
        assert_eq!(usd_of(figures), Some(5));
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
    fn many_contributions_merge_the_two_oldest_and_keep_the_total() {
        let mut ledger = Ledger::default();
        for day in 0..(MAX_CONTRIBUTIONS as u32 + 10) {
            ledger.apply(report("s1", Kind::Turn, None, tokens(1, 0)), Day::new(20_000 + day));
        }
        let key = ConversationKey { agent: "agent".into(), session: "s1".into() };
        let owned = &ledger.conversations[&key].figures[&Figure::Input];
        assert_eq!(owned.contributions.len(), MAX_CONTRIBUTIONS);
        assert_eq!(owned.contributions[0].amount, 11);
        assert_eq!(all_time(&ledger).input, Some(MAX_CONTRIBUTIONS as u64 + 10));
        // Each contribution's row holds it: a takeover leaves nothing.
        ledger.apply(report("s1", Kind::ConversationTotal, None, tokens(3, 0)), Day::new(20_100));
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
        assert!(ledger.rows.keys().any(|key| key.day == DayKey::Before));
        assert!(ledger.rows.keys().all(|key| match key.day {
            DayKey::Day(day) => day >= first_kept || ledger.rows.len() <= MAX_ROWS,
            DayKey::Before => true,
        }));
        assert!(!ledger.over_bound());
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

    /// A contribution to a merged day follows it to the `Before` row, so a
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
        assert_eq!(owned.contributions[0].day, DayKey::Before);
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
