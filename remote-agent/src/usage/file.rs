//! The ledger file (OpenSpec change `agents-usage-ledger`, design
//! decisions 2, 9 and 11): where it goes, and format 1's encoding and
//! decoding. `{"format": 1, "next_run": …, "rows": […], "conversations":
//! […], "limits": […]}`: unknown fields and entries a build doesn't know
//! (a figure, an owner or a limits source of a newer build's) are passed
//! over and absent ones default, so a newer build's file loads in an older
//! one (`process R15`); a format number this build doesn't know, bytes that
//! aren't one, or a file past [`MAX_LEDGER`] is [`Unreadable`], and the
//! shell keeps it aside. Format 1 is unreleased and amended in place until
//! it ships.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use brindle_remote_protocol::serde_json::{self, Map, Value, json};

use super::fold::{Contribution, Conversation, ConversationKey, LastKey, Limits, LimitsKey, Owned, Owner};
use super::{Currency, Day, DayKey, Figure, Figures, LimitSource, Ledger, RowKey, RunId, bounded, fold};

/// The format this build writes and reads.
pub const FORMAT: u64 = 1;

/// The largest ledger file read, in bytes; a larger one is unreadable, and
/// a ledger that would encode larger isn't written.
pub const MAX_LEDGER: usize = 16 * 1024 * 1024;

/// Why a ledger file wasn't read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unreadable {
    TooLarge { bytes: usize },
    /// Not JSON, or not the shape of a ledger.
    Malformed(String),
    /// A format this build doesn't know, or none.
    UnknownFormat(Option<u64>),
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unreadable::TooLarge { bytes } => write!(f, "the ledger is {bytes} bytes, past {MAX_LEDGER}"),
            Unreadable::Malformed(why) => write!(f, "the ledger isn't readable: {why}"),
            Unreadable::UnknownFormat(Some(format)) => {
                write!(f, "the ledger is format {format}, which this build doesn't read")
            }
            Unreadable::UnknownFormat(None) => write!(f, "the ledger names no format"),
        }
    }
}

/// The ledger file's name for server directory `server_dir`:
/// `usage-ledger-<h>.json`, `<h>` the FNV-1a hash of the directory's path,
/// so two server directories on one machine never share one.
pub fn ledger_name(server_dir: &Path) -> String {
    format!("usage-ledger-{:016x}.json", path_hash(server_dir))
}

/// The name an unreadable ledger is kept aside under, never overwritten:
/// `usage-ledger-<h>.unread-<epoch>.json`.
pub fn kept_aside_name(server_dir: &Path, epoch_seconds: u64) -> String {
    format!("usage-ledger-{:016x}.unread-{epoch_seconds}.json", path_hash(server_dir))
}

/// The temporary file a save writes before its rename, in the same folder.
pub fn temporary_name(server_dir: &Path) -> String {
    format!("usage-ledger-{:016x}.json.tmp", path_hash(server_dir))
}

/// Where the ledger of server directory `server_dir` goes: in it when
/// `BRINDLE_SERVER_DIR` named it (`explicit`), so each test's ledger is its
/// own (`testing R4`); else in the state directory; `None` without one (a
/// host with no ledger).
pub fn ledger_path(server_dir: &Path, explicit: bool, state_dir: Option<&Path>) -> Option<PathBuf> {
    let folder = match explicit {
        true => server_dir,
        false => state_dir?,
    };
    Some(folder.join(ledger_name(server_dir)))
}

/// FNV-1a (64-bit) over the path's encoded bytes, as the Windows pipe
/// names hash the server directory.
fn path_hash(path: &Path) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.as_os_str().as_encoded_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// The ledger's bytes in format 1, or why they would be past
/// [`MAX_LEDGER`].
pub fn encode(ledger: &Ledger) -> Result<Vec<u8>, String> {
    let rows: Vec<Value> = ledger
        .rows
        .iter()
        .map(|(key, row)| {
            let mut entry = Map::new();
            put_day(&mut entry, key.day);
            put_text(&mut entry, "profile", &key.profile);
            entry.insert("agent".into(), json!(key.agent));
            put_text(&mut entry, "title", &row.title);
            put_text(&mut entry, "model", &key.model);
            entry.insert("figures".into(), figures_value(&row.figures));
            Value::Object(entry)
        })
        .collect();
    let conversations: Vec<Value> = ledger
        .conversations
        .iter()
        .map(|(key, conversation)| {
            let figures: Vec<Value> = conversation
                .figures
                .iter()
                .map(|(figure, owned)| owned_value(figure, owned))
                .collect();
            let mut entry = Map::new();
            entry.insert("agent".into(), json!(key.agent));
            entry.insert("session".into(), json!(key.session));
            put_text(&mut entry, "profile", &conversation.profile);
            if conversation.adopted {
                entry.insert("adopted".into(), json!(true));
            }
            entry.insert("last_day".into(), json!(conversation.last_day.number()));
            entry.insert("figures".into(), Value::Array(figures));
            Value::Object(entry)
        })
        .collect();
    let limits: Vec<Value> = ledger
        .limits
        .iter()
        .map(|(key, limits)| {
            let mut entry = Map::new();
            put_text(&mut entry, "profile", &key.profile);
            entry.insert("agent".into(), json!(key.agent));
            entry.insert("source".into(), json!(limits.source.key()));
            entry.insert("reported_at".into(), json!(limits.reported_at));
            entry.insert("value".into(), limits.value.clone());
            Value::Object(entry)
        })
        .collect();
    let stored = json!({
        "format": FORMAT,
        "next_run": ledger.next_run,
        "rows": rows,
        "conversations": conversations,
        "limits": limits,
    });
    let bytes = serde_json::to_vec(&stored).map_err(|error| format!("can't encode the ledger: {error}"))?;
    match bytes.len() > MAX_LEDGER {
        true => Err(format!("the ledger would be {} bytes, past {MAX_LEDGER}", bytes.len())),
        false => Ok(bytes),
    }
}

fn owned_value(figure: &Figure, owned: &Owned) -> Value {
    let last: Vec<Value> = owned
        .last
        .iter()
        .map(|(key, value)| {
            let mut entry = Map::new();
            if let Some(run) = key.run {
                entry.insert("run".into(), json!(run.0));
            }
            put_text(&mut entry, "model", &key.model);
            entry.insert("value".into(), json!(value));
            Value::Object(entry)
        })
        .collect();
    let taken: Vec<Value> = owned
        .taken
        .iter()
        .map(|(model, amount)| {
            let mut entry = Map::new();
            put_text(&mut entry, "model", model);
            entry.insert("amount".into(), json!(amount));
            Value::Object(entry)
        })
        .collect();
    let contributions: Vec<Value> = owned
        .contributions
        .iter()
        .map(|contribution| {
            let mut entry = Map::new();
            put_day(&mut entry, contribution.day);
            put_text(&mut entry, "model", &contribution.model);
            entry.insert("amount".into(), json!(contribution.amount));
            Value::Object(entry)
        })
        .collect();
    let mut entry = Map::new();
    entry.insert("figure".into(), json!(figure.key()));
    entry.insert("owner".into(), json!(owned.owner.key()));
    entry.insert("last".into(), Value::Array(last));
    if !taken.is_empty() {
        entry.insert("taken".into(), Value::Array(taken));
    }
    entry.insert("contributions".into(), Value::Array(contributions));
    Value::Object(entry)
}

/// A row's or a contribution's day; none is before every day kept apart.
fn put_day(entry: &mut Map<String, Value>, day: DayKey) {
    match day {
        DayKey::Day(day) => {
            entry.insert("day".into(), json!(day.number()));
        }
        DayKey::Before => {}
    }
}

fn put_text(entry: &mut Map<String, Value>, key: &str, text: &Option<String>) {
    if let Some(text) = text {
        entry.insert(key.into(), json!(text));
    }
}

/// The figures as the file keeps them: absent ones left out, the cost by
/// currency code.
fn figures_value(figures: &Figures) -> Value {
    let mut entry = Map::new();
    for (figure, value) in figures.entries() {
        match figure {
            Figure::Cost(_) => {}
            Figure::Input
            | Figure::Output
            | Figure::CacheRead
            | Figure::CacheWrite
            | Figure::Thinking
            | Figure::Requests
            | Figure::Turns
            | Figure::Credits
            | Figure::Premium => {
                entry.insert(figure.key(), json!(value));
            }
        }
    }
    if !figures.cost.is_empty() {
        let cost: Map<String, Value> =
            figures.cost.iter().map(|(currency, nano)| (currency.as_str().to_string(), json!(nano.get()))).collect();
        entry.insert("cost".into(), Value::Object(cost));
    }
    Value::Object(entry)
}

/// The ledger in `bytes`, a file's whole contents.
pub fn decode(bytes: &[u8]) -> Result<Ledger, Unreadable> {
    if bytes.len() > MAX_LEDGER {
        return Err(Unreadable::TooLarge { bytes: bytes.len() });
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|error| Unreadable::Malformed(error.to_string()))?;
    let format = value.get("format").and_then(Value::as_u64);
    if format != Some(FORMAT) {
        return Err(Unreadable::UnknownFormat(format));
    }
    let top = object(&value, "the ledger")?;
    let mut ledger = Ledger { next_run: optional_u64(top, "next_run")?.unwrap_or(0), ..Ledger::default() };
    for row in array(top, "rows")? {
        let row = object(row, "a row")?;
        let key = RowKey {
            day: day_key(row)?,
            profile: optional_text(row, "profile")?,
            agent: optional_text(row, "agent")?.unwrap_or_default(),
            model: optional_text(row, "model")?,
        };
        let figures = match row.get("figures") {
            Some(figures) => figures_of(object(figures, "a row's figures")?)?,
            None => Figures::default(),
        };
        let title = optional_text(row, "title")?;
        let entry = ledger.rows.entry(key).or_default();
        entry.figures.merge(&figures);
        if title.is_some() {
            entry.title = title;
        }
    }
    for stored in array(top, "conversations")? {
        let stored = object(stored, "a conversation")?;
        let key = ConversationKey { agent: required_text(stored, "agent")?, session: required_text(stored, "session")? };
        let mut figures = BTreeMap::new();
        for owned in array(stored, "figures")? {
            let owned = object(owned, "a conversation's figure")?;
            let figure = Figure::from_key(&required_text(owned, "figure")?);
            let owner = Owner::from_key(&required_text(owned, "owner")?);
            let decoded = owned_of(owned)?;
            // A figure or an owner of a newer build's is passed over.
            if let (Some(figure), Some(owner)) = (figure, owner) {
                figures.insert(figure, Owned { owner, ..decoded });
            }
        }
        let last_day = optional_u64(stored, "last_day")?
            .and_then(|day| u32::try_from(day).ok())
            .ok_or_else(|| malformed("a conversation's `last_day`"))?;
        let conversation = Conversation {
            profile: optional_text(stored, "profile")?,
            adopted: optional_bool(stored, "adopted")?.unwrap_or(false),
            last_day: Day::new(last_day),
            figures,
        };
        ledger.conversations.insert(key, conversation);
    }
    for stored in array(top, "limits")? {
        let stored = object(stored, "a limits entry")?;
        let key = LimitsKey {
            profile: optional_text(stored, "profile")?,
            agent: optional_text(stored, "agent")?.unwrap_or_default(),
        };
        let source = LimitSource::from_key(&required_text(stored, "source")?);
        let reported_at = optional_u64(stored, "reported_at")?.ok_or_else(|| malformed("a limits entry's `reported_at`"))?;
        let value = stored.get("value").cloned().unwrap_or(Value::Null);
        let fits = |source: LimitSource| {
            serde_json::to_vec(&value).is_ok_and(|encoded| encoded.len() <= source.max_value())
        };
        // A source of a newer build's, or a value past its source's bound,
        // is passed over.
        if let Some(source) = source
            && fits(source)
        {
            ledger.limits.insert(key, Limits { source, value, reported_at });
        }
    }
    Ok(ledger)
}

/// A conversation's figure but its owner: the values last taken, what a
/// takeover took back, and its contributions, the newest
/// [`fold::MAX_CONTRIBUTIONS`] of those not empty.
fn owned_of(owned: &Map<String, Value>) -> Result<Owned, Unreadable> {
    let mut last = BTreeMap::new();
    for entry in array(owned, "last")? {
        let entry = object(entry, "a last value")?;
        let key = LastKey { run: optional_u64(entry, "run")?.map(RunId), model: optional_text(entry, "model")? };
        last.insert(key, required_u64(entry, "value")?);
    }
    let mut taken = BTreeMap::new();
    for entry in array(owned, "taken")? {
        let entry = object(entry, "a taken amount")?;
        taken.insert(optional_text(entry, "model")?, required_u64(entry, "amount")?);
    }
    let mut contributions = Vec::new();
    for entry in array(owned, "contributions")? {
        let entry = object(entry, "a contribution")?;
        let contribution = Contribution {
            day: day_key(entry)?,
            model: optional_text(entry, "model")?,
            amount: required_u64(entry, "amount")?,
        };
        if contribution.amount > 0 {
            contributions.push(contribution);
        }
    }
    let extra = contributions.len().saturating_sub(fold::MAX_CONTRIBUTIONS);
    contributions.drain(..extra);
    Ok(Owned { owner: Owner::Turn, last, taken, contributions })
}

/// The figures a file holds; a figure this build doesn't know, and a cost
/// under a code that isn't one, are passed over.
fn figures_of(stored: &Map<String, Value>) -> Result<Figures, Unreadable> {
    let mut figures = Figures::default();
    for (key, value) in stored {
        if key == "cost" {
            for (code, nano) in object(value, "a cost")? {
                let nano = nano.as_u64().ok_or_else(|| malformed("a cost's amount"))?;
                if let Some(currency) = Currency::new(code) {
                    figures.add(&Figure::Cost(currency), nano);
                }
            }
            continue;
        }
        let Some(figure) = Figure::from_key(key) else {
            continue;
        };
        let value = value.as_u64().ok_or_else(|| malformed(key))?;
        figures.add(&figure, value);
    }
    Ok(figures)
}

fn day_key(entry: &Map<String, Value>) -> Result<DayKey, Unreadable> {
    Ok(match optional_u64(entry, "day")? {
        None => DayKey::Before,
        Some(day) => DayKey::Day(Day::new(u32::try_from(day).map_err(|_| malformed("a day"))?)),
    })
}

fn malformed(what: &str) -> Unreadable {
    Unreadable::Malformed(format!("{what} isn't what a ledger holds there"))
}

fn object<'a>(value: &'a Value, what: &str) -> Result<&'a Map<String, Value>, Unreadable> {
    value.as_object().ok_or_else(|| malformed(what))
}

/// The array under `key`, empty when absent or null.
fn array<'a>(entry: &'a Map<String, Value>, key: &str) -> Result<&'a [Value], Unreadable> {
    match entry.get(key) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(items)) => Ok(items),
        Some(_) => Err(malformed(key)),
    }
}

/// The whole number under `key`, none when absent or null.
fn optional_u64(entry: &Map<String, Value>, key: &str) -> Result<Option<u64>, Unreadable> {
    match entry.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_u64().map(Some).ok_or_else(|| malformed(key)),
    }
}

fn required_u64(entry: &Map<String, Value>, key: &str) -> Result<u64, Unreadable> {
    optional_u64(entry, key)?.ok_or_else(|| malformed(key))
}

fn optional_bool(entry: &Map<String, Value>, key: &str) -> Result<Option<bool>, Unreadable> {
    match entry.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_bool().map(Some).ok_or_else(|| malformed(key)),
    }
}

/// The text under `key`, bounded as the ledger keeps it; none when absent
/// or null.
fn optional_text(entry: &Map<String, Value>, key: &str) -> Result<Option<String>, Unreadable> {
    match entry.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_str().map(|text| Some(bounded(text))).ok_or_else(|| malformed(key)),
    }
}

fn required_text(entry: &Map<String, Value>, key: &str) -> Result<String, Unreadable> {
    optional_text(entry, key)?.ok_or_else(|| malformed(key))
}

#[cfg(test)]
mod tests {
    use super::super::fold::Row;
    use super::super::fold::tests::{DAY, all_time, report, tokens, usd};
    use super::super::{Kind, LimitsReport, Origin, UsageReport};
    use super::*;

    /// A ledger with a row of each day kind, a conversation of each owner,
    /// and limits.
    fn sample() -> Ledger {
        let mut ledger = Ledger::default();
        let run = Kind::RunTotal(ledger.new_run());
        ledger.apply(report("s1", Kind::Turn, Some("m"), tokens(1200, 80)), DAY);
        ledger.apply(report("s1", run, Some("m"), usd(9_030_000)), DAY);
        ledger.apply(report("s2", Kind::ConversationTotal, None, tokens(40, 2)), DAY.minus(1));
        ledger.apply(report("s3", Kind::Records, None, Figures { credits_nano: Some(5), ..Default::default() }), DAY);
        ledger.apply(report("s2", Kind::ConversationTotal, None, tokens(50, 2)), DAY);
        ledger.apply(report("s4", Kind::Turn, None, tokens(3, 0)), DAY);
        ledger.apply(report("s4", Kind::ConversationTotal, None, tokens(10, 0)), DAY);
        ledger.apply(
            UsageReport::Limits(LimitsReport {
                profile: Some("Claude".into()),
                agent: "agent".into(),
                source: LimitSource::Claude,
                value: json!({"utilization": 0.42}),
                reported_at: 1_765_000_000,
            }),
            DAY,
        );
        // A quota snapshot (`agents-quota-status`), larger than another
        // source's bound.
        ledger.apply(
            UsageReport::Limits(LimitsReport {
                profile: Some("Codex".into()),
                agent: "codex-acp".into(),
                source: LimitSource::Quota,
                value: json!({"source": "acp", "observed_at": 1_765_000_100, "pools": [{"id": "codex", "label": "c".repeat(6000)}]}),
                reported_at: 1_765_000_100,
            }),
            DAY,
        );
        assert_eq!(ledger.limits.len(), 2);
        let before = RowKey { day: DayKey::Before, profile: None, agent: "old".into(), model: None };
        ledger.rows.insert(before, Row { title: Some("Old".into()), figures: tokens(3, 4) });
        ledger
    }

    fn loaded(ledger: &Ledger) -> Ledger {
        decode(&encode(ledger).unwrap()).unwrap()
    }

    /// The loaded ledger is the saved one, but for the day it last retired
    /// conversations, which isn't kept.
    #[test]
    fn a_ledger_round_trips() {
        let ledger = sample();
        assert!(ledger.conversations.values().any(|c| c.figures.values().any(|owned| !owned.taken.is_empty())));
        let back = loaded(&ledger);
        assert_eq!(back, Ledger { checked: None, ..ledger });
        // The quota entry is kept under its source's key.
        let text = String::from_utf8(encode(&back).unwrap()).unwrap();
        assert!(text.contains(r#""source":"quota""#), "{}", &text[..200.min(text.len())]);
    }

    /// Spec "Core killed and adopted": what the file keeps lets a re-read
    /// total add nothing and a new turn add one.
    #[test]
    fn a_loaded_ledger_counts_nothing_twice() {
        let mut ledger = Ledger::default();
        let run = Kind::RunTotal(ledger.new_run());
        let turn = || Figures { turns: Some(1), ..Default::default() };
        ledger.apply(report("s1", Kind::Turn, None, turn()), DAY);
        ledger.apply(report("s1", Kind::Turn, None, turn()), DAY);
        ledger.apply(report("s1", run, None, usd(10)), DAY);
        ledger.apply(report("s1", Kind::Records, None, Figures { requests: Some(4), ..Default::default() }), DAY);
        let mut again = loaded(&ledger);
        again.apply(report("s1", run, None, usd(10)), DAY);
        again.apply(report("s1", Kind::Records, None, Figures { requests: Some(4), ..Default::default() }), DAY);
        assert_eq!(all_time(&again), all_time(&ledger));
        again.apply(report("s1", Kind::Turn, None, turn()), DAY);
        assert_eq!(all_time(&again).turns, Some(3));
        // The run counter goes on.
        assert_ne!(again.new_run(), RunId(0));
    }

    #[test]
    fn unknown_fields_and_entries_are_passed_over() {
        let text = r#"{"format":1,"next_run":3,"future":{"a":1},
            "rows":[{"day":20800,"agent":"a","figures":{"input":5,"audio":9,"cost":{"USD":7,"":1}},"extra":true}],
            "conversations":[{"agent":"a","session":"s","last_day":20800,"figures":[
                {"figure":"audio","owner":"turn"},
                {"figure":"input","owner":"estimate"},
                {"figure":"input","owner":"turn","contributions":[{"day":20800,"amount":5},{"day":20800,"amount":0}],"new":1}]}],
            "limits":[{"agent":"a","source":"gemini","reported_at":1,"value":{}},
                {"agent":"a","source":"codex","reported_at":2,"value":{"primary":{}}}]}"#;
        let ledger = decode(text.as_bytes()).unwrap();
        assert_eq!(ledger.next_run, 3);
        let (key, row) = ledger.rows.iter().next().unwrap();
        assert_eq!((key.day, row.figures.input), (DayKey::Day(DAY), Some(5)));
        assert_eq!(row.figures.cost.len(), 1);
        let conversation = ledger.conversations.values().next().unwrap();
        assert_eq!(conversation.figures.len(), 1);
        assert_eq!(conversation.figures[&Figure::Input].contributions.len(), 1);
        assert_eq!(ledger.limits.len(), 1);
        assert_eq!(ledger.limits.values().next().unwrap().source, LimitSource::Codex);
        // Absent parts default.
        assert_eq!(decode(br#"{"format":1}"#), Ok(Ledger::default()));
    }

    /// Spec "An unreadable ledger": an unknown format, bytes that aren't a
    /// ledger, and a file past the bound.
    #[test]
    fn what_isnt_a_ledger_this_build_reads_is_unreadable() {
        assert_eq!(decode(br#"{"format":2,"rows":"new"}"#), Err(Unreadable::UnknownFormat(Some(2))));
        assert_eq!(decode(br#"{"rows":[]}"#), Err(Unreadable::UnknownFormat(None)));
        assert_eq!(decode(br#"{"format":"1"}"#), Err(Unreadable::UnknownFormat(None)));
        assert!(matches!(decode(b"not json"), Err(Unreadable::Malformed(_))));
        assert!(matches!(decode(b""), Err(Unreadable::Malformed(_))));
        assert!(matches!(decode(br#"{"format":1,"rows":[{"day":-1}]}"#), Err(Unreadable::Malformed(_))));
        assert!(matches!(decode(br#"{"format":1,"rows":{}}"#), Err(Unreadable::Malformed(_))));
        assert!(matches!(decode(br#"{"format":1,"conversations":[{"agent":"a"}]}"#), Err(Unreadable::Malformed(_))));
        assert!(matches!(decode(br#"[1]"#), Err(Unreadable::UnknownFormat(None))));
        let huge = vec![b' '; MAX_LEDGER + 1];
        assert_eq!(decode(&huge), Err(Unreadable::TooLarge { bytes: MAX_LEDGER + 1 }));
        for unreadable in [Unreadable::TooLarge { bytes: 1 }, Unreadable::Malformed("x".into()), Unreadable::UnknownFormat(None)] {
            assert!(!unreadable.to_string().is_empty());
        }
    }

    #[test]
    fn the_ledgers_place_is_the_server_directory_named_else_the_state_directory() {
        let server = Path::new("/run/user/1000/brindle");
        let state = Path::new("/home/u/.local/state/brindle");
        let name = ledger_name(server);
        assert!(name.starts_with("usage-ledger-") && name.ends_with(".json") && name.len() == 34, "{name}");
        assert_eq!(ledger_path(server, true, Some(state)), Some(server.join(&name)));
        assert_eq!(ledger_path(server, true, None), Some(server.join(&name)));
        assert_eq!(ledger_path(server, false, Some(state)), Some(state.join(&name)));
        assert_eq!(ledger_path(server, false, None), None);
        // Another server directory, another file.
        assert_ne!(ledger_name(Path::new("/run/user/1000/brindle-elevated")), name);
        let aside = kept_aside_name(server, 1_765_000_000);
        assert_eq!(aside, format!("{}.unread-1765000000.json", name.trim_end_matches(".json")));
        assert_eq!(temporary_name(server), format!("{name}.tmp"));
    }

    #[test]
    fn an_adopted_conversation_stays_adopted_through_the_file() {
        let mut ledger = Ledger::default();
        let UsageReport::Figures(mut first) = report("s9", Kind::ConversationTotal, None, tokens(40_000, 0)) else {
            unreachable!()
        };
        first.origin = Origin::Continued;
        ledger.apply(UsageReport::Figures(first), DAY);
        let mut again = loaded(&ledger);
        again.apply(report("s9", Kind::ConversationTotal, None, tokens(52_000, 0)), DAY);
        assert_eq!(all_time(&again).input, Some(12_000));
    }

    /// A fixed-seed xorshift, so the fuzz run is the same every time.
    struct XorShift(u64);

    impl XorShift {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            usize::try_from(self.0 % (n.max(1) as u64)).unwrap_or(0)
        }
    }

    /// Mutated ledger files never panic the decoder, and whatever it reads
    /// saves and reads back the same.
    #[test]
    fn mutated_files_never_panic_the_decoder() {
        let mut rng = XorShift(0x5eed_1ed6_e2f1_1e00);
        let seed = encode(&sample()).unwrap();
        let alphabet = b"{}[]\":,0123456789-.eE \\nulltruefalse\xff\xc3format";
        let mut read = 0;
        for _ in 0..5000 {
            let mut bytes = seed.clone();
            for _ in 0..=rng.below(6) {
                let at = rng.below(bytes.len() + 1);
                match rng.below(4) {
                    0 if at < bytes.len() => {
                        bytes.remove(at);
                    }
                    1 | 2 => bytes.insert(at, alphabet[rng.below(alphabet.len())]),
                    _ => bytes.truncate(at.max(bytes.len() / 2)),
                }
            }
            if let Ok(ledger) = decode(&bytes) {
                read += 1;
                let again = loaded(&ledger);
                assert_eq!(again, ledger, "{}", String::from_utf8_lossy(&bytes));
            }
        }
        // Some mutations still read, so the property was exercised.
        assert!(read > 0);
    }
}
