//! Codex's rollouts (OpenSpec change `agents-usage-codex`, decisions 3 and
//! 5): where they are, which one is a session's, and the newest
//! `token_count` record's `rate_limits` in a rollout's tail.
//!
//! A rollout is `<home>/sessions/YYYY/MM/DD/rollout-<local time>-<id>.jsonl`,
//! `<id>` the ACP session id; a `session/resume` in a new agent appends to
//! the same file (capture C1, codex-cli 0.172.0). Each turn ends with one
//! `{"timestamp", "ordinal", "type": "event_msg", "payload": {"type":
//! "token_count", "info", "rate_limits"}}` line, written before the
//! prompt's answer (capture C2). The rollout holds whole conversations, so
//! only a line that mentions `"token_count"` is decoded, and only its
//! `rate_limits` and time are kept, with, for the usage ledger
//! (`agents-usage-ledger`, decision 6), its `info.total_token_usage` and
//! the newest `turn_context` line's model.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use brindle_remote_protocol::serde_json::{self, Map, Value};

/// The most of a rollout read, from its end: the newest record is in the
/// last few KiB, and a turn's output between two records is rarely more.
pub const TAIL: u64 = 1024 * 1024;

/// A line longer than this is skipped unread: a `token_count` record is
/// about 1 KiB, and a long line is a message or a tool's output.
pub const MAX_RECORD_LINE: usize = 64 * 1024;

/// How many of the newest day folders the walk looks in when the session
/// id names no day, or none of its days holds the file.
pub const FALLBACK_DAYS: usize = 31;

/// Codex's sessions folder for an agent with environment `env` and home
/// `agent_home` (the seam's `platform::agent_home`): `$CODEX_HOME/sessions`
/// when `CODEX_HOME` is set, not empty and absolute, else
/// `<home>/.codex/sessions` (`%USERPROFILE%\.codex` on Windows, capture
/// C3). A relative `CODEX_HOME` is relative to a directory the server
/// can't know for certain, so it reads nothing (`None`).
pub fn codex_sessions_dir(env: &BTreeMap<String, String>, agent_home: Option<&Path>) -> Option<PathBuf> {
    match env.get("CODEX_HOME").filter(|home| !home.is_empty()) {
        Some(home) => {
            let home = Path::new(home);
            home.is_absolute().then(|| home.join("sessions"))
        }
        None => agent_home.map(|home| home.join(".codex").join("sessions")),
    }
}

/// A day folder under `sessions`: `YYYY/MM/DD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day {
    pub year: i64,
    pub month: u32,
    pub day: u32,
}

impl Day {
    /// The day `days` days after 1970-01-01 (proleptic Gregorian).
    pub fn from_unix_days(days: i64) -> Day {
        // Howard Hinnant's `civil_from_days`.
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        Day {
            year,
            month: u32::try_from(month).unwrap_or(1),
            day: u32::try_from(day).unwrap_or(1),
        }
    }

    /// The folder's path under `sessions`.
    pub fn path(self) -> PathBuf {
        PathBuf::from(format!("{:04}", self.year))
            .join(format!("{:02}", self.month))
            .join(format!("{:02}", self.day))
    }
}

/// The day folders to look in first for `session_id`'s rollout: when the
/// id is a UUIDv7, the UTC day of its time and the days before and after,
/// which hold the folder whether Codex names it by the local or the UTC
/// day at any offset from UTC−12 to UTC+14. Empty for any other id.
pub fn rollout_days(session_id: &str) -> Vec<Day> {
    let Some(millis) = uuid_v7_millis(session_id) else {
        return Vec::new();
    };
    let days = i64::try_from(millis / 86_400_000).unwrap_or(0);
    [days, days + 1, days - 1].into_iter().map(Day::from_unix_days).collect()
}

/// The Unix time in milliseconds of a UUIDv7 (its first 48 bits), or
/// `None` when `id` isn't a hyphenated UUID of version 7.
fn uuid_v7_millis(id: &str) -> Option<u64> {
    let bytes = id.as_bytes();
    let shaped = bytes.len() == 36
        && bytes.iter().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        });
    if !shaped || bytes.get(14) != Some(&b'7') {
        return None;
    }
    let hex: String = id.get(..8)?.chars().chain(id.get(9..13)?.chars()).collect();
    u64::from_str_radix(&hex, 16).ok()
}

/// Whether `file_name` is a rollout of `session_id`:
/// `rollout-<anything>-<session_id>.jsonl`.
pub fn is_rollout_of(file_name: &str, session_id: &str) -> bool {
    if session_id.is_empty() {
        return false;
    }
    file_name
        .strip_prefix("rollout-")
        .and_then(|rest| rest.strip_suffix(".jsonl"))
        .and_then(|rest| rest.strip_suffix(session_id))
        .is_some_and(|rest| rest.ends_with('-'))
}

/// The newest of `names` that is a rollout of `session_id`: the greatest,
/// which is the newest by Codex's time prefix.
pub fn newest_rollout<'a>(names: impl Iterator<Item = &'a str>, session_id: &str) -> Option<&'a str> {
    names.filter(|name| is_rollout_of(name, session_id)).max()
}

/// The names among `names` that are a number of `digits` digits (a year's
/// folder 4, a month's or a day's 2), newest first: the fallback walk's
/// order.
pub fn numbered_newest_first<'a>(names: impl Iterator<Item = &'a str>, digits: usize) -> Vec<&'a str> {
    let mut found: Vec<&str> = names
        .filter(|name| name.len() == digits && name.bytes().all(|byte| byte.is_ascii_digit()))
        .collect();
    found.sort_unstable_by(|a, b| b.cmp(a));
    found
}

/// The rollout of `session_id` under the sessions folder, as a path
/// relative to it: first in [`rollout_days`]' folders, then in the newest
/// [`FALLBACK_DAYS`] day folders, newest first. `list(dir, limit)` gives at
/// most `limit` names in `dir` (relative to the sessions folder; empty for
/// a folder that can't be read), and the walk reads at most `entries`
/// names in all.
pub fn find_rollout(
    session_id: &str,
    entries: usize,
    mut list: impl FnMut(&Path, usize) -> Vec<String>,
) -> Option<PathBuf> {
    let mut left = entries;
    // The one reader of folders: within what is left of the bound.
    let mut read = |dir: &Path, left: &mut usize| -> Vec<String> {
        if *left == 0 {
            return Vec::new();
        }
        let mut found = list(dir, *left);
        found.truncate(*left);
        *left -= found.len();
        found
    };
    let mut tried = Vec::new();
    for day in rollout_days(session_id) {
        let day = day.path();
        let names = read(&day, &mut left);
        if let Some(name) = newest_rollout(names.iter().map(String::as_str), session_id) {
            return Some(day.join(name));
        }
        tried.push(day);
    }
    let mut days = Vec::new();
    let years = read(Path::new(""), &mut left);
    'years: for year in numbered_newest_first(years.iter().map(String::as_str), 4) {
        let year = PathBuf::from(year);
        let months = read(&year, &mut left);
        for month in numbered_newest_first(months.iter().map(String::as_str), 2) {
            let month = year.join(month);
            let found = read(&month, &mut left);
            for day in numbered_newest_first(found.iter().map(String::as_str), 2) {
                let day = month.join(day);
                if !tried.contains(&day) {
                    days.push(day);
                }
                if days.len() == FALLBACK_DAYS {
                    break 'years;
                }
            }
        }
    }
    for day in days {
        let names = read(&day, &mut left);
        if let Some(name) = newest_rollout(names.iter().map(String::as_str), session_id) {
            return Some(day.join(name));
        }
    }
    None
}

/// What a rollout's tail held.
#[derive(Debug, Clone, PartialEq)]
pub enum Scan {
    /// The newest `token_count` record whose `rate_limits` is an object:
    /// that object as read, every key, and the record's `timestamp`.
    Found { rate_limits: Map<String, Value>, timestamp: Option<String> },
    /// No such record in the tail.
    NotFound,
}

/// What a found record keeps in the conversation's `files`, under
/// `codex`: `{"rate_limits": …, "timestamp": …}`, the time left out when
/// the record had none.
pub fn entry(rate_limits: Map<String, Value>, timestamp: Option<String>) -> Map<String, Value> {
    let mut entry = Map::new();
    entry.insert("rate_limits".into(), Value::Object(rate_limits));
    if let Some(timestamp) = timestamp {
        entry.insert("timestamp".into(), Value::String(timestamp));
    }
    entry
}

/// The newest `token_count` record with `rate_limits` in `tail`, the last
/// bytes of a rollout; `from_start` when they begin at its first byte.
///
/// Walks the lines from the end. The last counts only when it ends in a
/// line feed (a record still being written is skipped), and the first only
/// when `from_start`, since the read may have cut it. A line past
/// [`MAX_RECORD_LINE`] is skipped unread, and only one that holds the
/// bytes `"token_count"` is decoded. A record of another shape, a `null` or
/// missing `rate_limits`, and a line that isn't JSON are skipped. Never
/// panics, on any bytes (`railway R5`).
pub fn newest_limits(tail: &[u8], from_start: bool) -> Scan {
    let mut lines: Vec<&[u8]> = tail.split(|byte| *byte == b'\n').collect();
    // The part after the last line feed: empty, or a line being written.
    lines.pop();
    let complete = if from_start { &lines[..] } else { lines.get(1..).unwrap_or(&[]) };
    for line in complete.iter().rev() {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.len() > MAX_RECORD_LINE || !contains(line, b"\"token_count\"") {
            continue;
        }
        if let Some(found) = record(line) {
            return found;
        }
    }
    Scan::NotFound
}

/// A `token_count` record's `rate_limits` and time, or `None` for any
/// other line.
fn record(line: &[u8]) -> Option<Scan> {
    let Value::Object(mut record) = serde_json::from_slice::<Value>(line).ok()? else {
        return None;
    };
    if record.get("type").and_then(Value::as_str) != Some("event_msg") {
        return None;
    }
    let timestamp = record.get("timestamp").and_then(Value::as_str).map(str::to_owned);
    let Some(Value::Object(payload)) = record.get_mut("payload") else {
        return None;
    };
    if payload.get("type").and_then(Value::as_str) != Some("token_count") {
        return None;
    }
    match payload.remove("rate_limits") {
        Some(Value::Object(rate_limits)) => Some(Scan::Found { rate_limits, timestamp }),
        Some(Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_)) | None => None,
    }
}

/// The longest model name kept from a `turn_context` line, in bytes.
pub const MAX_MODEL: usize = 256;

/// The most whole-number fields kept of a `total_token_usage`.
const MAX_TOTAL_FIELDS: usize = 16;

/// What a rollout's tail says of the conversation's usage
/// (`agents-usage-ledger`, decision 6): the newest `token_count` record's
/// `info.total_token_usage` (the conversation's running total, its
/// whole-number fields as read) and the newest `turn_context` line's
/// `payload.model` (capture U4, codex-cli 0.176.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Usage {
    pub total: Option<Map<String, Value>>,
    pub model: Option<String>,
}

/// The newest `total_token_usage` and model in `tail`, read as
/// [`newest_limits`] reads: complete lines from the end, the first only
/// when `from_start`, a line past [`MAX_RECORD_LINE`] skipped unread, and
/// only one that holds the bytes `"token_count"` or `"turn_context"`
/// decoded. A model past [`MAX_MODEL`] isn't kept. Never panics, on any
/// bytes (`railway R5`).
pub fn newest_usage(tail: &[u8], from_start: bool) -> Usage {
    let mut lines: Vec<&[u8]> = tail.split(|byte| *byte == b'\n').collect();
    lines.pop();
    let complete = if from_start { &lines[..] } else { lines.get(1..).unwrap_or(&[]) };
    let mut usage = Usage::default();
    for line in complete.iter().rev() {
        if usage.total.is_some() && usage.model.is_some() {
            break;
        }
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.len() > MAX_RECORD_LINE {
            continue;
        }
        let counts = usage.total.is_none() && contains(line, b"\"token_count\"");
        let context = usage.model.is_none() && contains(line, b"\"turn_context\"");
        if !counts && !context {
            continue;
        }
        let Ok(Value::Object(record)) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let kind = record.get("type").and_then(Value::as_str);
        let payload = record.get("payload");
        if counts
            && kind == Some("event_msg")
            && payload.and_then(|payload| payload.get("type")).and_then(Value::as_str) == Some("token_count")
            && let Some(Value::Object(total)) =
                payload.and_then(|payload| payload.get("info")).and_then(|info| info.get("total_token_usage"))
        {
            let whole: Map<String, Value> = total
                .iter()
                .filter(|(key, value)| key.len() <= MAX_MODEL && value.is_u64())
                .take(MAX_TOTAL_FIELDS)
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            usage.total = Some(whole);
        }
        if context
            && kind == Some("turn_context")
            && let Some(model) = payload.and_then(|payload| payload.get("model")).and_then(Value::as_str)
            && model.len() <= MAX_MODEL
        {
            usage.model = Some(model.to_owned());
        }
    }
    usage
}

/// What a read of a rollout's `tail` keeps in the conversation's `files`,
/// under `codex`: the newest limits' [`entry`], with the conversation's
/// `total_token_usage` and `model` ([`newest_usage`]) beside them, or
/// `None` when the tail holds none of them.
pub fn tail_entry(tail: &[u8], from_start: bool) -> Option<Map<String, Value>> {
    let Usage { total, model } = newest_usage(tail, from_start);
    let mut kept = match newest_limits(tail, from_start) {
        Scan::Found { rate_limits, timestamp } => entry(rate_limits, timestamp),
        Scan::NotFound if total.is_none() && model.is_none() => return None,
        Scan::NotFound => Map::new(),
    };
    if let Some(total) = total {
        kept.insert("total_token_usage".into(), Value::Object(total));
    }
    if let Some(model) = model {
        kept.insert("model".into(), Value::String(model));
    }
    Some(kept)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Capture C1: the three `token_count` lines of one conversation's
    /// rollout (codex-cli 0.172.0, ChatGPT free plan), redacted.
    const C1: &str = include_str!("../../tests/fixtures/rollout/codex-0.172.0-token-count.jsonl");

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    fn found(scan: &Scan) -> (&Map<String, Value>, Option<&str>) {
        match scan {
            Scan::Found { rate_limits, timestamp } => (rate_limits, timestamp.as_deref()),
            Scan::NotFound => panic!("no record found"),
        }
    }

    fn token_count(primary: f64, stamp: &str) -> String {
        format!(
            r#"{{"timestamp":"{stamp}","ordinal":1,"type":"event_msg","payload":{{"type":"token_count","info":null,"rate_limits":{{"limit_id":"codex","primary":{{"used_percent":{primary},"window_minutes":300,"resets_at":1798167105}},"secondary":null,"plan_type":"plus"}}}}}}"#
        )
    }

    #[cfg(unix)]
    const ABSOLUTE: &str = "/srv/codex";
    #[cfg(windows)]
    const ABSOLUTE: &str = r"C:\codex";

    #[test]
    fn the_sessions_folder_is_codex_home_else_dot_codex_in_the_agents_home() {
        let home = Path::new(ABSOLUTE).join("home");
        assert_eq!(
            codex_sessions_dir(&env(&[("CODEX_HOME", ABSOLUTE)]), Some(&home)),
            Some(Path::new(ABSOLUTE).join("sessions"))
        );
        let dot = Some(home.join(".codex").join("sessions"));
        assert_eq!(codex_sessions_dir(&env(&[("CODEX_HOME", "")]), Some(&home)), dot);
        assert_eq!(codex_sessions_dir(&env(&[]), Some(&home)), dot);
        assert_eq!(codex_sessions_dir(&env(&[]), None), None);
        // Set but relative: relative to what, the server can't tell.
        assert_eq!(codex_sessions_dir(&env(&[("CODEX_HOME", "codex")]), Some(&home)), None);
        // Set: the home isn't needed.
        assert!(codex_sessions_dir(&env(&[("CODEX_HOME", ABSOLUTE)]), None).is_some());
    }

    #[test]
    fn a_uuid_v7_names_its_utc_day_and_the_days_around_it() {
        // The fixtures' id: 0x01a2238db7e9 ms is 2026-11-28T19:06:59.945Z.
        let days = rollout_days("01a2238d-b7e9-7032-a977-e0b568f07971");
        let day = |year, month, day| Day { year, month, day };
        assert_eq!(days, vec![day(2026, 11, 28), day(2026, 11, 29), day(2026, 11, 27)]);
        assert_eq!(days[0].path(), PathBuf::from("2026").join("11").join("28"));
        // Just after midnight UTC on 2027-01-01 (1798761600001 ms = 0x1a2ce8bd401):
        // the day before is in the year before.
        let days = rollout_days("01a2ce8b-d401-7000-8000-000000000001");
        assert_eq!(days, vec![day(2027, 1, 1), day(2027, 1, 2), day(2026, 12, 31)]);
        // A leap day.
        assert_eq!(Day::from_unix_days(20_513), day(2026, 3, 1));
        assert_eq!(Day::from_unix_days(19_782), day(2024, 2, 29));
        assert_eq!(Day::from_unix_days(0), day(1970, 1, 1));
    }

    #[test]
    fn any_other_id_names_no_day() {
        for id in [
            "s1",
            "",
            "6f9619ff-8b86-4d01-b42d-00cf4fc964ff",
            "01a2238d-b7e9-7032-a977-e0b568f0797",
            "01a2238db7e9-7032-a977-e0b568f079711",
            "01a2238d-b7e9-7032-a977-e0b568f0797g",
        ] {
            assert_eq!(rollout_days(id), Vec::new(), "{id}");
        }
    }

    #[test]
    fn a_rollout_is_named_by_its_id_at_the_end() {
        let id = "00000000-0000-7000-8000-000000000001";
        assert!(is_rollout_of(&format!("rollout-2026-12-11T09-22-39-{id}.jsonl"), id));
        assert!(!is_rollout_of(&format!("rollout-2026-12-11T09-22-39-{id}.json"), id));
        assert!(!is_rollout_of(&format!("rollout-{id}-2026-12-11.jsonl"), id));
        assert!(!is_rollout_of(&format!("rollout-2026-12-11T09-22-39x{id}.jsonl"), id));
        assert!(!is_rollout_of(&format!("other-2026-{id}.jsonl"), id));
        assert!(!is_rollout_of("rollout--.jsonl", ""));
        assert!(!is_rollout_of("rollout-1-a.jsonl", "1-a"), "the time prefix can't be empty");
        let names = [
            format!("rollout-2026-12-11T09-22-39-{id}.jsonl"),
            format!("rollout-2026-12-11T10-00-00-{id}.jsonl"),
            "rollout-2026-12-11T11-00-00-00000000-0000-7000-8000-000000000002.jsonl".to_owned(),
        ];
        assert_eq!(
            newest_rollout(names.iter().map(String::as_str), id),
            Some(names[1].as_str())
        );
        assert_eq!(newest_rollout(names.iter().map(String::as_str), "s9"), None);
    }

    #[test]
    fn numbered_folders_are_listed_newest_first() {
        let names = ["2025", "2026", "x2026", "202", "20260", "2024", ".tmp"];
        assert_eq!(numbered_newest_first(names.into_iter(), 4), ["2026", "2025", "2024"]);
        assert_eq!(numbered_newest_first(["01", "12", "1", "09"].into_iter(), 2), ["12", "09", "01"]);
    }

    /// A sessions folder of `(relative dir, names)`, and the folders read.
    struct Tree {
        dirs: BTreeMap<PathBuf, Vec<String>>,
        read: Vec<PathBuf>,
    }

    impl Tree {
        fn new(dirs: &[(&str, &[&str])]) -> Self {
            let dirs = dirs
                .iter()
                .map(|(dir, names)| {
                    let path = dir.split('/').filter(|part| !part.is_empty()).collect::<PathBuf>();
                    (path, names.iter().map(|name| (*name).to_owned()).collect())
                })
                .collect();
            Tree { dirs, read: Vec::new() }
        }

        fn find(&mut self, id: &str, entries: usize) -> Option<PathBuf> {
            find_rollout(id, entries, |dir, limit| {
                self.read.push(dir.to_path_buf());
                let mut names = self.dirs.get(dir).cloned().unwrap_or_default();
                names.truncate(limit);
                names
            })
        }
    }

    const V7: &str = "01a2238d-b7e9-7032-a977-e0b568f07971";

    #[test]
    fn a_rollout_is_found_in_its_ids_days_first() {
        let name = format!("rollout-2026-11-28T14-06-59-{V7}.jsonl");
        // The local day after the UTC one (UTC+5 past 19:00).
        let mut tree = Tree::new(&[("2026/11/29", &["rollout-x-other.jsonl", &name])]);
        assert_eq!(tree.find(V7, 100), Some(["2026", "11", "29", &name].iter().collect()));
        assert_eq!(tree.read.len(), 2, "the UTC day, then the next: {:?}", tree.read);
    }

    #[test]
    fn any_other_id_is_looked_for_in_the_newest_folders() {
        let name = "rollout-2026-01-02T03-04-05-s1.jsonl";
        let mut tree = Tree::new(&[
            ("", &["2025", "2026", "tmp"]),
            ("2026", &["01", "02"]),
            ("2026/02", &["01"]),
            ("2026/01", &["02", "01"]),
            ("2026/01/02", &[name]),
        ]);
        assert_eq!(tree.find("s1", 100), Some(["2026", "01", "02", name].iter().collect()));
        assert_eq!(tree.find("s2", 100), None);
        // Within the bound: one name too few, and the file isn't reached.
        let mut tree = Tree::new(&[("", &["2026"]), ("2026", &["01"]), ("2026/01", &["02"]), ("2026/01/02", &[name])]);
        assert_eq!(tree.find("s1", 3), None);
        assert_eq!(tree.find("s1", 4), Some(["2026", "01", "02", name].iter().collect()));
    }

    #[test]
    fn the_fallback_stops_at_its_day_count_and_skips_days_tried() {
        let days: Vec<String> = (1..=28).map(|day| format!("{day:02}")).collect();
        let days: Vec<&str> = days.iter().map(String::as_str).collect();
        let mut tree = Tree::new(&[("", &["2026"]), ("2026", &["11", "10"]), ("2026/11", &days), ("2026/10", &days)]);
        assert_eq!(tree.find(V7, 10_000), None);
        let day_reads = tree.read.iter().filter(|dir| dir.components().count() == 3).count();
        // 3 of the id's days, then 31 others: 2026/11/27 and 28 were tried.
        assert_eq!(day_reads, 3 + FALLBACK_DAYS);
        let unique: std::collections::BTreeSet<_> = tree.read.iter().collect();
        assert_eq!(unique.len(), tree.read.len(), "no folder read twice");
    }

    #[test]
    fn capture_c1s_newest_record_is_found() {
        let scan = newest_limits(C1.as_bytes(), true);
        let (rate_limits, timestamp) = found(&scan);
        assert_eq!(timestamp, Some("2026-12-11T14:23:10.029Z"));
        assert_eq!(rate_limits["limit_id"], "codex");
        assert_eq!(rate_limits["plan_type"], "free");
        assert_eq!(rate_limits["primary"]["window_minutes"], 43200);
        assert_eq!(rate_limits["primary"]["used_percent"], 9.0);
        assert_eq!(rate_limits["secondary"], Value::Null);
        assert_eq!(rate_limits["credits"]["has_credits"], false);
        // Every key kept, as read, and nothing of `info`.
        assert_eq!(rate_limits.len(), 9);
        assert!(!rate_limits.contains_key("info"));
        // Without its last line, the one before.
        let two: Vec<&str> = C1.lines().take(2).collect();
        let scan = newest_limits(format!("{}\n", two.join("\n")).as_bytes(), true);
        assert_eq!(found(&scan).1, Some("2026-12-11T14:22:52.331Z"));
    }

    #[test]
    fn the_entry_holds_the_limits_and_their_time() {
        let mut limits = Map::new();
        limits.insert("plan_type".into(), Value::from("free"));
        let kept = entry(limits.clone(), Some("t".into()));
        assert_eq!(kept["rate_limits"]["plan_type"], "free");
        assert_eq!(kept["timestamp"], "t");
        assert!(entry(limits, None).get("timestamp").is_none());
    }

    #[test]
    fn the_first_line_counts_only_from_the_files_start() {
        let one = format!("{}\n", token_count(42.0, "t1"));
        assert_eq!(found(&newest_limits(one.as_bytes(), true)).1, Some("t1"));
        assert_eq!(newest_limits(one.as_bytes(), false), Scan::NotFound);
        // A cut first line is skipped, a whole second one found.
        let cut = format!("{}\n{}\n", &token_count(1.0, "t0")[40..], token_count(42.0, "t1"));
        assert_eq!(found(&newest_limits(cut.as_bytes(), false)).1, Some("t1"));
    }

    #[test]
    fn a_last_line_still_being_written_is_skipped() {
        let tail = format!("{}\n{}", token_count(42.0, "t1"), token_count(57.0, "t2"));
        let scan = newest_limits(tail.as_bytes(), true);
        assert_eq!(found(&scan).0["primary"]["used_percent"], 42.0);
        // With its line feed, it counts; a CR before it too.
        let tail = format!("{}\r\n{}\r\n", token_count(42.0, "t1"), token_count(57.0, "t2"));
        assert_eq!(found(&newest_limits(tail.as_bytes(), true)).1, Some("t2"));
    }

    #[test]
    fn a_long_line_is_skipped_unread() {
        let long = format!(
            r#"{{"timestamp":"t2","type":"event_msg","payload":{{"type":"token_count","pad":"{}","rate_limits":{{"a":1}}}}}}"#,
            "x".repeat(MAX_RECORD_LINE)
        );
        let tail = format!("{}\n{long}\n", token_count(42.0, "t1"));
        assert_eq!(found(&newest_limits(tail.as_bytes(), true)).1, Some("t1"));
    }

    #[test]
    fn a_null_or_missing_rate_limits_is_skipped_for_an_older_object() {
        // Unpinned: an API-key login's record wasn't captured (C1); the
        // survey's shape with `rate_limits` null or absent.
        let null = r#"{"timestamp":"t2","type":"event_msg","payload":{"type":"token_count","info":{},"rate_limits":null}}"#;
        let absent = r#"{"timestamp":"t3","type":"event_msg","payload":{"type":"token_count","info":{}}}"#;
        let tail = format!("{}\n{null}\n{absent}\n", token_count(42.0, "t1"));
        assert_eq!(found(&newest_limits(tail.as_bytes(), true)).1, Some("t1"));
        assert_eq!(newest_limits(format!("{null}\n{absent}\n").as_bytes(), true), Scan::NotFound);
    }

    #[test]
    fn token_count_inside_a_message_is_not_a_record() {
        let message = r#"{"timestamp":"t2","type":"response_item","payload":{"type":"message","content":"see \"token_count\" and rate_limits: {}"}}"#;
        let quoted = r#"{"timestamp":"t3","type":"event_msg","payload":{"type":"agent_message","message":"{\"type\":\"token_count\",\"rate_limits\":{\"a\":1}}"}}"#;
        let tail = format!("{}\n{message}\n{quoted}\n", token_count(42.0, "t1"));
        assert_eq!(found(&newest_limits(tail.as_bytes(), true)).1, Some("t1"));
    }

    #[test]
    fn other_shapes_and_bytes_are_skipped() {
        for line in [
            r#"not json "token_count""#,
            r#"["token_count"]"#,
            r#"{"type":"event_msg","payload":"token_count"}"#,
            r#"{"type":"event_msg","payload":{"type":"token_count","rate_limits":"busy"}}"#,
            r#"{"type":"event_msg","payload":{"type":"token_count","rate_limits":[1]}}"#,
            r#"{"type":"event_msg","payload":{"type":"token_count","rate_limits":7}}"#,
            r#"{"type":7,"payload":{"type":"token_count","rate_limits":{}}}"#,
            r#"{"type":"token_usage_record","payload":{"type":"token_count","rate_limits":{}}}"#,
            r#"{"type":"event_msg","payload":{"type":["token_count"],"rate_limits":{}}}"#,
            "\u{0}\u{ff}\"token_count\"",
        ] {
            assert_eq!(newest_limits(format!("{line}\n").as_bytes(), true), Scan::NotFound, "{line}");
        }
        let bad_utf8 = [b"\xff\xfe\"token_count\"\n".as_slice(), token_count(1.0, "t").as_bytes(), b"\n"].concat();
        assert_eq!(found(&newest_limits(&bad_utf8, true)).1, Some("t"));
        // A record whose timestamp isn't a string keeps none.
        let odd = r#"{"timestamp":5,"type":"event_msg","payload":{"type":"token_count","rate_limits":{}}}"#;
        assert_eq!(found(&newest_limits(format!("{odd}\n").as_bytes(), true)).1, None);
        assert_eq!(newest_limits(b"", true), Scan::NotFound);
        assert_eq!(newest_limits(b"\n\n\n", false), Scan::NotFound);
    }

    /// A `turn_context` line in capture U4's shape (codex-cli 0.176.1: its
    /// payload keys, the model under `model`), values made up.
    fn turn_context(model: &str) -> String {
        format!(
            r#"{{"timestamp":"t","type":"turn_context","payload":{{"turn_id":"u","root_turn_id":"u","cwd":"/w","approval_policy":"never","approvals_reviewer":"user","sandbox_policy":{{"type":"read-only"}},"file_system_sandbox_policy":null,"permission_profile":null,"model":"{model}","effort":"medium","summary":"auto","comp_hash":"h","disabled_plugin_ids":[],"multi_agent_version":1,"realtime_active":false}}}}"#
        )
    }

    /// `agents-usage-ledger` decision 6: capture C1's newest running
    /// total, its whole-number fields as read, and the newest
    /// `turn_context`'s model.
    #[test]
    fn the_tail_gives_the_newest_total_and_model() {
        let usage = newest_usage(C1.as_bytes(), true);
        let total = usage.total.expect("a total");
        assert_eq!(total["input_tokens"], 42861);
        assert_eq!(total["cached_input_tokens"], 36096);
        assert_eq!(total["output_tokens"], 25);
        assert_eq!(total["reasoning_output_tokens"], 8);
        assert_eq!(total["total_tokens"], 42886);
        assert_eq!(total.len(), 6);
        assert_eq!(usage.model, None);
        let tail = format!("{}\n{}\n{}\n{}\n", turn_context("gpt-old"), C1.trim_end(), turn_context("gpt-6-luna"), "{}");
        let usage = newest_usage(tail.as_bytes(), true);
        assert_eq!(usage.model.as_deref(), Some("gpt-6-luna"));
        assert_eq!(usage.total.map(|total| total["total_tokens"].clone()), Some(Value::from(42886)));
        // A record with `info` null, and odd fields, are passed over.
        let null = r#"{"type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":null}}"#;
        let odd = r#"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":-1,"output_tokens":"2","total_tokens":3}}}}"#;
        let usage = newest_usage(format!("{odd}\n{null}\n").as_bytes(), true);
        assert_eq!(Value::Object(usage.total.expect("a total")), serde_json::json!({"total_tokens": 3}));
        let long = turn_context(&"m".repeat(MAX_MODEL + 1));
        assert_eq!(newest_usage(format!("{long}\n").as_bytes(), true), Usage::default());
        let wrong = r#"{"type":"turn_context","payload":{"model":7}}"#;
        assert_eq!(newest_usage(format!("{wrong}\n").as_bytes(), true), Usage::default());
        // The first line only from the file's start.
        let one = format!("{}\n", turn_context("m"));
        assert_eq!(newest_usage(one.as_bytes(), false), Usage::default());
    }

    #[test]
    fn the_tail_entry_holds_limits_total_and_model() {
        let tail = format!("{}\n{}\n", turn_context("gpt-6-luna"), C1.trim_end());
        let kept = tail_entry(tail.as_bytes(), true).expect("an entry");
        assert_eq!(kept["rate_limits"]["plan_type"], "free");
        assert_eq!(kept["timestamp"], "2026-12-11T14:23:10.029Z");
        assert_eq!(kept["total_token_usage"]["total_tokens"], 42886);
        assert_eq!(kept["model"], "gpt-6-luna");
        // Within the reader's bound on an entry.
        assert!(serde_json::to_vec(&kept).unwrap().len() < 4 * 1024);
        // A total without limits; nothing at all.
        let bare = r#"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":3}},"rate_limits":null}}"#;
        let kept = tail_entry(format!("{bare}\n").as_bytes(), true).expect("an entry");
        assert_eq!(Value::Object(kept), serde_json::json!({"total_token_usage": {"total_tokens": 3}}));
        assert_eq!(tail_entry(b"{}\n", true), None);
    }

    /// A fixed-seed xorshift, so the fuzz run is the same every time.
    struct XorShift(u64);

    impl XorShift {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }

        fn below(&mut self, n: usize) -> usize {
            usize::try_from(self.next() % (n.max(1) as u64)).unwrap_or(0)
        }
    }

    /// Random bytes, and C1's records cut at every length and spliced with
    /// noise, never panic; a cut that keeps a whole record finds one.
    #[test]
    fn no_bytes_make_the_decoder_panic() {
        let mut rng = XorShift(0x5eed_c0de_1234_5678);
        let pieces: [&[u8]; 7] = [b"\n", b"\"token_count\"", b"{", b"}", b"\r", C1.as_bytes(), b"\"turn_context\""];
        for _ in 0..4000 {
            let mut bytes = Vec::new();
            for _ in 0..rng.below(12) {
                match rng.below(3) {
                    0 => bytes.extend((0..rng.below(40)).map(|_| rng.next() as u8)),
                    _ => bytes.extend_from_slice(pieces[rng.below(pieces.len())]),
                }
            }
            let cut = rng.below(bytes.len() + 1);
            let _ = newest_limits(&bytes[..cut], rng.below(2) == 0);
            let _ = newest_limits(&bytes[cut..], rng.below(2) == 0);
            let _ = tail_entry(&bytes[..cut], rng.below(2) == 0);
        }
        let all = C1.as_bytes();
        for cut in 0..all.len() {
            let _ = newest_limits(&all[..cut], true);
            let _ = newest_limits(&all[cut..], false);
        }
        let first_end = C1.find('\n').map_or(0, |at| at + 1);
        for cut in first_end..all.len() {
            assert!(matches!(newest_limits(&all[..cut], true), Scan::Found { .. }), "cut at {cut}");
        }
    }
}
