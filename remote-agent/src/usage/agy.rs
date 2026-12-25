//! Antigravity's limits as its own CLI prints them (OpenSpec change
//! `agents-usage-antigravity`, design decisions 1 and 3): `agy usage
//! --json`, and `agy usage`'s tab-separated rows from an `agy` too old for
//! `--json`.
//!
//! Pure (`fcis R1`): which program is Antigravity's ([`reader_of`]), the
//! command and its environment, the two parsers, and the closed outcome of
//! a read ([`outcome`], from the seam's [`RunOutcome`]s). The core's shell
//! (`server/core/usage.rs`) runs the commands through `run_bounded` and
//! hands the outcomes in with the time it read them. Nothing here panics
//! on what the program printed (`railway R5`).
//!
//! - **Groups are pools:** a group's `id`, else its name, is the pool's id
//!   and its name the label; [`QuotaSource::AgyCli`]; `exhausted` when a
//!   bucket has nothing left, else `available`.
//! - **Buckets are meters:** id and name as given; `5h` is 300 minutes,
//!   `weekly` a week, any other window kept as sent; the share used is 100%
//!   less `remaining_fraction` ([`Share::of_remaining`]); `reset_time`
//!   read as RFC 3339, none when absent or unreadable; `description` kept
//!   in the meter's `extra`.
//! - **Text rows** map the same way, the window from the bucket's name
//!   (`Five Hour`, `Weekly`); a row that doesn't split into four fields, or
//!   whose percent isn't one, is left out and counted.
//! - **Bounds** are the quota model's: [`MAX_QUOTA_POOLS`] groups,
//!   [`MAX_QUOTA_METERS`] buckets each, texts of [`MAX_QUOTA_TEXT`], at most
//!   [`MAX_QUOTA`] encoded; what is left out is counted in `omitted`.

use std::collections::BTreeMap;
use std::time::Duration;

use brindle_remote_protocol::client::names_agy;
use brindle_remote_protocol::serde_json::{self, Map, Value};
use brindle_transcript::{
    MeterStatus, PoolState, QuotaMeter, QuotaPool, QuotaSnapshot, QuotaSource, Share, WindowLength, parse_rfc3339,
};

use super::{MAX_TEXT, bounded};
use crate::program::RunOutcome;
use crate::acp::limits::{MAX_QUOTA, MAX_QUOTA_METERS, MAX_QUOTA_POOLS, MAX_QUOTA_TEXT};

// Every text is kept with the ledger's `bounded`, whose bound is the quota
// model's.
const _: () = assert!(MAX_TEXT == MAX_QUOTA_TEXT);

/// The longest one run of `agy usage` may take before it is killed.
pub const AGY_TIME: Duration = Duration::from_secs(10);

/// The most of a run's stdout read.
pub const MAX_AGY_OUTPUT: usize = 256 * 1024;

/// The most of a run's stderr read.
pub const MAX_AGY_ERRORS: usize = 16 * 1024;

/// The arguments of the first run: the JSON form.
pub const JSON_ARGS: [&str; 2] = ["usage", "--json"];

/// The arguments of the second run, after an exit 2 (an `agy` without
/// `--json`): the text form.
pub const TEXT_ARGS: [&str; 1] = ["usage"];

/// The exit code of an `agy` that doesn't know a flag.
const UNKNOWN_FLAG: i32 = 2;

/// A program that is Antigravity's CLI: what the reader runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgyReader {
    /// The program as configured (an absolute path, or a name found on
    /// the `PATH` of the environment it runs with).
    pub program: String,
}

/// The reader for `program`, when it is Antigravity's (`names_agy`: its
/// file name, case aside and with `.exe` or `.cmd` dropped, is `agy`);
/// none for any other, so a client never makes the core run another
/// program this way.
pub fn reader_of(program: &str) -> Option<AgyReader> {
    names_agy(program).then(|| AgyReader { program: program.to_owned() })
}

/// The environment a read runs with: the profile's `env` over the core's
/// own (`core`), and `NO_COLOR=1`.
pub fn run_env(env: &BTreeMap<String, String>, core: impl IntoIterator<Item = (String, String)>) -> BTreeMap<String, String> {
    let mut merged: BTreeMap<String, String> = core.into_iter().collect();
    merged.extend(env.iter().map(|(key, value)| (key.clone(), value.clone())));
    merged.insert("NO_COLOR".into(), "1".into());
    merged
}

/// Whether a JSON run's outcome asks for the text run: `agy` exited 2, a
/// flag it doesn't know.
pub fn wants_text(json: &RunOutcome) -> bool {
    matches!(json, RunOutcome::Exited { code: Some(UNKNOWN_FLAG), .. })
}

/// How a read of Antigravity's limits ended (`types R1`): every way it
/// can fail is one of these, shown on the profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgyRead {
    Read(QuotaSnapshot),
    /// The program isn't on the host.
    NotFound,
    /// It exited with an error: its code (none when a signal ended it or
    /// it couldn't be started), and Antigravity's own `Error:` line, the
    /// prefix dropped, at most [`MAX_QUOTA_TEXT`] bytes, control
    /// characters replaced; none when it printed none (`types R7`).
    Failed { code: Option<i32>, message: Option<String> },
    /// It ran past [`AGY_TIME`].
    TimedOut,
    /// It printed what the parser can't read, saying why.
    Unreadable(String),
}

impl AgyRead {
    /// Why a failed read failed, as the profile shows it, naming the
    /// program as configured; none for a read.
    pub fn reason(&self, program: &str) -> Option<String> {
        match self {
            AgyRead::Read(_) => None,
            AgyRead::NotFound => Some(format!("{program} wasn't found on this host")),
            AgyRead::Failed { message: Some(message), .. } => Some(message.clone()),
            AgyRead::Failed { code: Some(code), message: None } => Some(format!("{program} usage exited with code {code}")),
            AgyRead::Failed { code: None, message: None } => Some(format!("{program} usage ended without an exit code")),
            AgyRead::TimedOut => Some(format!("{program} usage took longer than {} seconds", AGY_TIME.as_secs())),
            AgyRead::Unreadable(why) => Some(format!("{program} usage printed limits that can't be read: {why}")),
        }
    }
}

/// The outcome of a read from its JSON run and, after an exit 2, its text
/// run, read at `observed_at` (epoch seconds, the shell's wall clock).
pub fn outcome(json: RunOutcome, text: Option<RunOutcome>, observed_at: u64) -> AgyRead {
    match (wants_text(&json), text) {
        (true, Some(text)) => one_run(text, observed_at, parse_text),
        (true, None) | (false, _) => one_run(json, observed_at, parse_json),
    }
}

/// One run's outcome, its stdout read by `parse` on exit 0.
fn one_run(run: RunOutcome, observed_at: u64, parse: fn(&[u8], u64) -> Result<QuotaSnapshot, String>) -> AgyRead {
    match run {
        RunOutcome::Exited { code: Some(0), stdout, .. } => match parse(&stdout, observed_at) {
            Ok(snapshot) => AgyRead::Read(snapshot),
            Err(why) => AgyRead::Unreadable(why),
        },
        RunOutcome::Exited { code, stderr, .. } => AgyRead::Failed { code, message: error_line(&stderr) },
        RunOutcome::Killed => AgyRead::Failed { code: None, message: None },
        RunOutcome::NotFound => AgyRead::NotFound,
        RunOutcome::TimedOut => AgyRead::TimedOut,
        RunOutcome::Failed(why) => AgyRead::Failed { code: None, message: Some(bounded(&why)) },
    }
}

/// The last stderr line starting `Error: `, that prefix dropped, bounded
/// and printable; none when there is none, or it says nothing after it.
fn error_line(stderr: &[u8]) -> Option<String> {
    String::from_utf8_lossy(stderr)
        .lines()
        .rev()
        .find_map(|line| line.trim_end_matches('\r').strip_prefix("Error: ").map(bounded))
        .filter(|message| !message.is_empty())
}

/// `agy usage --json`'s stdout as a snapshot read at `observed_at`: its
/// `command.data.groups`, or why it can't be read.
pub fn parse_json(stdout: &[u8], observed_at: u64) -> Result<QuotaSnapshot, String> {
    let value: Value = serde_json::from_slice(stdout).map_err(|error| format!("not JSON ({error})"))?;
    let data = value.get("command").and_then(|command| command.get("data")).ok_or("no command data")?;
    let groups = data.get("groups").and_then(Value::as_array).ok_or("no groups")?;
    let mut omitted: u32 = 0;
    let mut pools = Vec::new();
    for group in groups {
        if pools.len() == MAX_QUOTA_POOLS {
            omitted = omitted.saturating_add(1);
            continue;
        }
        match json_pool(group, &mut omitted) {
            Some(pool) => pools.push(pool),
            None => omitted = omitted.saturating_add(1),
        }
    }
    let mut extra = Map::new();
    if let Some(description) = data.get("description").and_then(Value::as_str) {
        extra.insert("description".into(), Value::String(bounded(description)));
    }
    Ok(within_bounds(QuotaSnapshot { source: QuotaSource::AgyCli, observed_at, pools, extra, omitted }))
}

/// A group as a pool, its buckets as meters (one left out counted); none
/// for a group with no name.
fn json_pool(group: &Value, omitted: &mut u32) -> Option<QuotaPool> {
    let name = group.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).map(bounded)?;
    let id = group.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()).map(bounded).unwrap_or_else(|| name.clone());
    let mut meters = Vec::new();
    for bucket in group.get("buckets").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default() {
        if meters.len() == MAX_QUOTA_METERS {
            *omitted = omitted.saturating_add(1);
            continue;
        }
        match json_meter(bucket) {
            Some(meter) => meters.push(meter),
            None => *omitted = omitted.saturating_add(1),
        }
    }
    Some(pool_of(id, name, group.get("description").and_then(Value::as_str).map(bounded), meters))
}

/// A bucket as a meter; none for one with no id or no remaining fraction.
fn json_meter(bucket: &Value) -> Option<QuotaMeter> {
    let id = bucket.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()).map(bounded)?;
    let remaining = bucket.get("remaining_fraction").and_then(Value::as_f64)?;
    let share = Share::of_remaining(remaining)?;
    let window = match bucket.get("window").and_then(Value::as_str) {
        Some("5h") => WindowLength::Minutes(300),
        Some("weekly") => WindowLength::Minutes(10_080),
        Some(other) if !other.is_empty() => WindowLength::Other(bounded(other)),
        Some(_) | None => WindowLength::Unstated,
    };
    let mut extra = Map::new();
    if let Some(description) = bucket.get("description").and_then(Value::as_str) {
        extra.insert("description".into(), Value::String(bounded(description)));
    }
    Some(QuotaMeter {
        id,
        label: bucket.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).map(bounded),
        window,
        share: Some(share),
        amounts: None,
        resets_at: bucket.get("reset_time").and_then(Value::as_str).and_then(parse_rfc3339),
        status: MeterStatus::Unstated,
        extra,
    })
}

/// `agy usage`'s rows (`<group>\t<bucket name>\t<remaining %>\t<reset or
/// empty>`) as a snapshot read at `observed_at`: one pool per group in the
/// order first seen, a row that isn't one left out and counted; why when
/// no row reads.
pub fn parse_text(stdout: &[u8], observed_at: u64) -> Result<QuotaSnapshot, String> {
    let text = String::from_utf8_lossy(stdout);
    let mut omitted: u32 = 0;
    let mut groups: Vec<(String, Vec<QuotaMeter>)> = Vec::new();
    let mut read = 0usize;
    for line in text.lines().map(|line| line.trim_end_matches('\r')).filter(|line| !line.trim().is_empty()) {
        let Some((group, meter)) = text_row(line) else {
            omitted = omitted.saturating_add(1);
            continue;
        };
        read += 1;
        let pools = groups.len();
        match groups.iter_mut().find(|(name, _)| *name == group) {
            Some((_, meters)) if meters.len() < MAX_QUOTA_METERS => meters.push(meter),
            Some(_) => omitted = omitted.saturating_add(1),
            None if pools < MAX_QUOTA_POOLS => groups.push((group, vec![meter])),
            None => omitted = omitted.saturating_add(1),
        }
    }
    if read == 0 {
        return Err(if omitted == 0 { "no rows".into() } else { format!("no row of {omitted} reads") });
    }
    let pools = groups.into_iter().map(|(name, meters)| pool_of(name.clone(), name, None, meters)).collect();
    Ok(within_bounds(QuotaSnapshot { source: QuotaSource::AgyCli, observed_at, pools, extra: Map::new(), omitted }))
}

/// A text row's group and its meter; none for a row that doesn't split
/// into four fields or whose percent isn't one.
fn text_row(line: &str) -> Option<(String, QuotaMeter)> {
    let fields: Vec<&str> = line.split('\t').collect();
    let [group, name, percent, reset] = fields.as_slice() else { return None };
    let (group, name) = (group.trim(), name.trim());
    if group.is_empty() || name.is_empty() {
        return None;
    }
    let remaining: f64 = percent.trim().strip_suffix('%')?.trim().parse().ok()?;
    let share = Share::of_remaining(remaining / 100.0)?;
    let lower = name.to_ascii_lowercase();
    let window = if lower.contains("five hour") || lower.contains("5h") || lower.contains("5-hour") {
        WindowLength::Minutes(300)
    } else if lower.contains("weekly") || lower.contains("week") {
        WindowLength::Minutes(10_080)
    } else {
        WindowLength::Unstated
    };
    let name = bounded(name);
    let meter = QuotaMeter {
        id: name.clone(),
        label: Some(name),
        window,
        share: Some(share),
        amounts: None,
        resets_at: parse_rfc3339(reset.trim()),
        status: MeterStatus::Unstated,
        extra: Map::new(),
    };
    Some((bounded(group), meter))
}

/// A pool of Antigravity's: `exhausted` when a meter has nothing left,
/// else `available`.
fn pool_of(id: String, name: String, description: Option<String>, meters: Vec<QuotaMeter>) -> QuotaPool {
    let exhausted = meters.iter().any(|meter| meter.share.is_some_and(|share| share.tenths() >= 1000));
    QuotaPool {
        id,
        label: Some(name),
        description,
        url: None,
        state: if exhausted { PoolState::Exhausted } else { PoolState::Available },
        meters,
        extra: Map::new(),
    }
}

/// The snapshot within [`MAX_QUOTA`] encoded: its descriptions go first,
/// then its last pools, each counted.
fn within_bounds(mut snapshot: QuotaSnapshot) -> QuotaSnapshot {
    let encoded = |snapshot: &QuotaSnapshot| serde_json::to_vec(snapshot).map_or(usize::MAX, |bytes| bytes.len());
    if encoded(&snapshot) > MAX_QUOTA && !snapshot.extra.is_empty() {
        snapshot.omitted = snapshot.omitted.saturating_add(1);
        snapshot.extra.clear();
    }
    while encoded(&snapshot) > MAX_QUOTA && snapshot.pools.pop().is_some() {
        snapshot.omitted = snapshot.omitted.saturating_add(1);
    }
    snapshot
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_797_570_000;
    const JSON: &[u8] = include_bytes!("agy/fixtures/usage-json.stdout.txt");
    const TEXT: &[u8] = include_bytes!("agy/fixtures/usage-text.stdout.txt");
    const OFFLINE: &[u8] = include_bytes!("agy/fixtures/offline.stderr.txt");
    const BAD_FLAG: &[u8] = include_bytes!("agy/fixtures/bad-flag.stderr.txt");
    const HELP: &[u8] = include_bytes!("agy/fixtures/usage-help.stderr.txt");

    fn exited(code: i32, stdout: &[u8], stderr: &[u8]) -> RunOutcome {
        RunOutcome::Exited { code: Some(code), stdout: stdout.to_vec(), stderr: stderr.to_vec(), truncated: false }
    }

    fn read(outcome: AgyRead) -> QuotaSnapshot {
        match outcome {
            AgyRead::Read(snapshot) => snapshot,
            other => panic!("not a read: {other:?}"),
        }
    }

    /// A meter's id, window, share in tenths and reset.
    type MeterShape = (String, WindowLength, u32, Option<u64>);

    /// Each pool's id and its meters' shapes.
    fn shape(snapshot: &QuotaSnapshot) -> Vec<(String, Vec<MeterShape>)> {
        snapshot
            .pools
            .iter()
            .map(|pool| {
                let meters = pool
                    .meters
                    .iter()
                    .map(|meter| (meter.id.clone(), meter.window.clone(), meter.share.map_or(0, Share::tenths), meter.resets_at))
                    .collect();
                (pool.id.clone(), meters)
            })
            .collect()
    }

    #[test]
    fn the_json_reads_two_groups_of_used_shares() {
        let snapshot = read(outcome(exited(0, JSON, b""), None, NOW));
        assert_eq!((snapshot.source.clone(), snapshot.observed_at, snapshot.omitted), (QuotaSource::AgyCli, NOW, 0));
        let week = WindowLength::Minutes(10_080);
        let five = WindowLength::Minutes(300);
        assert_eq!(
            shape(&snapshot),
            vec![
                (
                    "Gemini Models".into(),
                    vec![
                        ("gemini-weekly".into(), week.clone(), 732, parse_rfc3339("2026-12-22T17:43:09Z")),
                        ("gemini-5h".into(), five.clone(), 214, parse_rfc3339("2026-12-18T05:30:33Z")),
                    ]
                ),
                (
                    "Claude and GPT models".into(),
                    vec![
                        ("3p-weekly".into(), week, 500, parse_rfc3339("2026-12-18T15:47:02Z")),
                        // A full bucket: nothing used, no reset.
                        ("3p-5h".into(), five, 0, None),
                    ]
                ),
            ]
        );
        let gemini = &snapshot.pools[0];
        assert_eq!(gemini.label.as_deref(), Some("Gemini Models"));
        assert_eq!(gemini.state, PoolState::Available);
        assert!(gemini.description.as_deref().is_some_and(|text| text.starts_with("Models within this group")));
        assert_eq!(gemini.meters[0].label.as_deref(), Some("Weekly Limit Remaining"));
        assert!(gemini.meters[0].extra["description"].as_str().is_some_and(|text| text.contains("weekly limit")));
        assert!(snapshot.extra["description"].as_str().is_some_and(|text| text.starts_with("Within each group")));
    }

    #[test]
    fn seven_tenths_left_is_thirty_percent_used() {
        let stdout = br#"{"command":{"data":{"groups":[{"name":"Gemini Models","buckets":[
            {"id":"gemini-5h","name":"Five Hour Limit Remaining","window":"5h","remaining_fraction":0.7,"reset_time":"2026-12-18T12:00:00Z"}]}]}}}"#;
        let snapshot = read(outcome(exited(0, stdout, b""), None, NOW));
        assert_eq!(
            shape(&snapshot),
            vec![("Gemini Models".into(), vec![("gemini-5h".into(), WindowLength::Minutes(300), 300, parse_rfc3339("2026-12-18T12:00:00Z"))])]
        );
    }

    #[test]
    fn an_old_agy_is_read_in_its_text_form() {
        let json = exited(2, b"", BAD_FLAG);
        assert!(wants_text(&json));
        let snapshot = read(outcome(json, Some(exited(0, TEXT, b"")), NOW));
        let week = WindowLength::Minutes(10_080);
        let five = WindowLength::Minutes(300);
        assert_eq!(
            shape(&snapshot),
            vec![
                (
                    "Gemini Models".into(),
                    vec![
                        ("Weekly Limit Remaining".into(), week.clone(), 730, parse_rfc3339("2026-12-22T17:43:09Z")),
                        ("Five Hour Limit Remaining".into(), five.clone(), 210, parse_rfc3339("2026-12-18T05:30:33Z")),
                    ]
                ),
                (
                    "Claude and GPT models".into(),
                    vec![
                        ("Weekly Limit Remaining".into(), week, 500, parse_rfc3339("2026-12-18T15:47:02Z")),
                        ("Five Hour Limit Remaining".into(), five, 0, None),
                    ]
                ),
            ]
        );
        // The spec's row.
        let row = b"Gemini Models\tFive Hour Limit Remaining\t70%\t2026-12-18T12:00:00Z\n";
        let snapshot = read(outcome(exited(2, b"", BAD_FLAG), Some(exited(0, row, b"")), NOW));
        assert_eq!(snapshot.pools[0].meters[0].share, Some(Share::from_tenths(300)));
        // An exit 2 with no text run yet is the flag's failure.
        assert_eq!(
            outcome(exited(2, b"", BAD_FLAG), None, NOW),
            AgyRead::Failed { code: Some(2), message: Some("flags provided but not defined: -bogus".into()) }
        );
        // Only an exit 2 asks for the text form.
        for other in [exited(0, JSON, b""), exited(1, b"", OFFLINE), RunOutcome::NotFound, RunOutcome::TimedOut] {
            assert!(!wants_text(&other), "{other:?}");
        }
    }

    #[test]
    fn an_error_exit_says_antigravitys_words() {
        let failed = outcome(exited(1, b"", OFFLINE), None, NOW);
        let AgyRead::Failed { code: Some(1), message: Some(message) } = &failed else { panic!("{failed:?}") };
        assert!(message.starts_with("retrieving quota summary: failed to retrieve user quota summary"), "{message}");
        assert!(message.len() <= MAX_QUOTA_TEXT, "{}", message.len());
        assert_eq!(failed.reason("agy").as_deref(), Some(message.as_str()));
        // No `Error:` line: the code alone.
        let quiet = outcome(exited(3, b"", HELP), None, NOW);
        assert_eq!(quiet, AgyRead::Failed { code: Some(3), message: None });
        assert_eq!(quiet.reason("agy").as_deref(), Some("agy usage exited with code 3"));
        // An `Error:` line that says nothing is none.
        let blank = outcome(exited(1, b"", b"Error: \n"), None, NOW);
        assert_eq!(blank, AgyRead::Failed { code: Some(1), message: None });
        // Control characters are replaced; the last `Error:` line counts.
        let noisy = outcome(exited(1, b"", b"Error: first\nError: second\x1b[31m\r\n"), None, NOW);
        assert_eq!(noisy, AgyRead::Failed { code: Some(1), message: Some("second\u{fffd}[31m".into()) });
    }

    #[test]
    fn the_seams_failures_are_their_own_outcomes() {
        assert_eq!(outcome(RunOutcome::NotFound, None, NOW), AgyRead::NotFound);
        assert_eq!(outcome(RunOutcome::NotFound, None, NOW).reason("agy").as_deref(), Some("agy wasn't found on this host"));
        assert_eq!(outcome(RunOutcome::TimedOut, None, NOW), AgyRead::TimedOut);
        assert_eq!(outcome(RunOutcome::Killed, None, NOW).reason("agy").as_deref(), Some("agy usage ended without an exit code"));
        assert_eq!(
            AgyRead::TimedOut.reason("/opt/agy").as_deref(),
            Some("/opt/agy usage took longer than 10 seconds")
        );
        assert_eq!(
            outcome(RunOutcome::Failed("permission denied".into()), None, NOW),
            AgyRead::Failed { code: None, message: Some("permission denied".into()) }
        );
        // The text run's own failure is the read's.
        assert_eq!(outcome(exited(2, b"", BAD_FLAG), Some(RunOutcome::TimedOut), NOW), AgyRead::TimedOut);
    }

    #[test]
    fn output_it_cant_read_says_why() {
        for (stdout, why) in [
            (&b""[..], "not JSON"),
            (b"Gemini Models\tWeekly\t27%\t\n", "not JSON"),
            (br#"{"command":{"name":"usage"}}"#, "no command data"),
            (br#"{"command":{"data":{"groups":{}}}}"#, "no groups"),
        ] {
            let AgyRead::Unreadable(said) = outcome(exited(0, stdout, b""), None, NOW) else { panic!("{stdout:?}") };
            assert!(said.starts_with(why), "{said}");
        }
        // A truncated JSON.
        let cut = &JSON[..JSON.len() / 2];
        assert!(matches!(outcome(exited(0, cut, b""), None, NOW), AgyRead::Unreadable(_)));
        assert_eq!(
            AgyRead::Unreadable("no groups".into()).reason("agy").as_deref(),
            Some("agy usage printed limits that can't be read: no groups")
        );
        // An empty text run.
        assert_eq!(outcome(exited(2, b"", b""), Some(exited(0, b"", b"")), NOW), AgyRead::Unreadable("no rows".into()));
    }

    #[test]
    fn fractions_past_the_ends_are_clamped_and_odd_buckets_kept_or_counted() {
        let stdout = br#"{"command":{"data":{"groups":[{"id":"g","name":"Gemini Models","buckets":[
            {"id":"over","name":"Over","window":"5h","remaining_fraction":1.2},
            {"id":"under","name":"Under","window":"weekly","remaining_fraction":-0.1,"reset_time":"soon"},
            {"id":"day","name":"Daily","window":"daily","remaining_fraction":0.5},
            {"id":"none","name":"No fraction","window":"5h"},
            {"name":"No id","window":"5h","remaining_fraction":0.5}]},
            {"buckets":[]}]}}}"#;
        let snapshot = read(outcome(exited(0, stdout, b""), None, NOW));
        assert_eq!(
            shape(&snapshot),
            vec![(
                "g".into(),
                vec![
                    ("over".into(), WindowLength::Minutes(300), 0, None),
                    ("under".into(), WindowLength::Minutes(10_080), 1000, None),
                    ("day".into(), WindowLength::Other("daily".into()), 500, None),
                ]
            )]
        );
        // Two buckets and a nameless group left out.
        assert_eq!(snapshot.omitted, 3);
        assert_eq!(snapshot.pools[0].state, PoolState::Exhausted, "a bucket with nothing left");
        assert_eq!(snapshot.pools[0].label.as_deref(), Some("Gemini Models"));
    }

    #[test]
    fn a_bad_text_row_is_counted_and_the_rest_kept() {
        let stdout = b"Gemini Models\tWeekly Limit Remaining\t27%\t2026-12-22T17:43:09Z\n\
            only\tthree\tfields\n\
            Gemini Models\tFive Hour Limit Remaining\tmany\t\n\
            Gemini Models\tFive Hour Limit Remaining\t79%\t\n";
        let snapshot = read(outcome(exited(2, b"", b""), Some(exited(0, stdout, b"")), NOW));
        assert_eq!(snapshot.omitted, 2);
        assert_eq!(snapshot.pools.len(), 1);
        assert_eq!(snapshot.pools[0].meters.len(), 2);
        assert_eq!(snapshot.pools[0].meters[1].resets_at, None);
    }

    #[test]
    fn the_counts_and_texts_stay_within_the_models_bounds() {
        let long = "x".repeat(4 * MAX_QUOTA_TEXT);
        let bucket = serde_json::json!({"id": long, "name": long, "window": long, "remaining_fraction": 0.5,
            "reset_time": "2026-12-18T12:00:00Z", "description": long});
        let group = serde_json::json!({"name": long, "description": long, "buckets": vec![bucket; MAX_QUOTA_METERS + 3]});
        let stdout = serde_json::json!({"command": {"data": {"description": long, "groups": vec![group; MAX_QUOTA_POOLS + 2]}}});
        let snapshot = read(outcome(exited(0, &serde_json::to_vec(&stdout).unwrap(), b""), None, NOW));
        assert!(snapshot.pools.len() <= MAX_QUOTA_POOLS);
        assert!(snapshot.pools.iter().all(|pool| pool.meters.len() <= MAX_QUOTA_METERS));
        assert!(snapshot.pools.iter().all(|pool| pool.id.len() <= MAX_QUOTA_TEXT));
        assert!(serde_json::to_vec(&snapshot).unwrap().len() <= MAX_QUOTA);
        assert!(snapshot.omitted > 0);
    }

    #[test]
    fn only_antigravitys_program_has_a_reader() {
        for agy in ["agy", "AGY.EXE", "agy.cmd", "/opt/bin/agy"] {
            assert_eq!(reader_of(agy), Some(AgyReader { program: agy.into() }), "{agy}");
        }
        for other in ["codex-acp", "npx"] {
            assert_eq!(reader_of(other), None, "{other}");
        }
    }

    #[test]
    fn the_profiles_environment_goes_over_the_cores_without_colour() {
        let core = [("HOME".to_string(), "/home/core".to_string()), ("PATH".to_string(), "/usr/bin".to_string())];
        let profile = BTreeMap::from([("PATH".to_string(), "/opt/agy:/usr/bin".to_string()), ("NO_COLOR".to_string(), "0".to_string())]);
        let env = run_env(&profile, core);
        assert_eq!(env["HOME"], "/home/core");
        assert_eq!(env["PATH"], "/opt/agy:/usr/bin");
        assert_eq!(env["NO_COLOR"], "1");
    }

    /// A fixed-seed xorshift, so the fuzz run is the same every time.
    struct XorShift(u64);

    impl XorShift {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n.max(1) as u64) as usize
        }
    }

    /// Both parsers over the fixtures cut, spliced and with bytes changed:
    /// never a panic, and every snapshot within its bounds.
    #[test]
    fn neither_parser_panics_on_any_bytes() {
        let mut rng = XorShift(0x9e37_79b9_7f4a_7c15);
        let seeds = [JSON, TEXT, OFFLINE, BAD_FLAG, HELP];
        let noise = b"\t\n\r%{}[]\":,-.0123456789eE\xc3\xa9\xff\x00 ";
        for _ in 0..3_000 {
            let seed = seeds[rng.below(seeds.len())];
            let mut bytes = seed[..rng.below(seed.len() + 1)].to_vec();
            for _ in 0..rng.below(8) {
                if bytes.is_empty() {
                    break;
                }
                let at = rng.below(bytes.len());
                bytes[at] = noise[rng.below(noise.len())];
            }
            bytes.extend_from_slice(&seeds[rng.below(seeds.len())][..rng.below(64)]);
            for snapshot in [parse_json(&bytes, NOW), parse_text(&bytes, NOW)].into_iter().flatten() {
                assert!(snapshot.pools.len() <= MAX_QUOTA_POOLS);
                assert!(serde_json::to_vec(&snapshot).unwrap().len() <= MAX_QUOTA);
            }
            let _ = outcome(exited(1, &bytes, &bytes), None, NOW);
        }
    }
}
