//! What a zone has highlighted, and what it still has to
//! (`agents-code-highlighting`, design decisions 3, 4 and 5).
//!
//! A GPUI-free model the zone's entity owns, as it owns the chat model
//! (`fcis R5`, `R8`): the entity says what code its blocks show
//! ([`HighlightCache::want`]), runs the [`Job`] it gets back on the
//! background executor, and applies the result ([`HighlightCache::apply`]);
//! drawing only reads ([`HighlightCache::get`]). Every decision is here, pure
//! and unit-tested, and none of it reads the clock or the environment
//! (`fcis R1`–`R3`).
//!
//! - **Keys** name a block across redraws ([`CodeKey`]); none is an index
//!   into what is drawn, so a splice above a block doesn't re-highlight it
//!   (`types R5`).
//! - **Streaming**: per key the cache keeps the text up to the last complete
//!   line that is done, its spans and the engine's [`Resume`] after it. A
//!   later text that starts with that prefix is tokenized from there; the
//!   incomplete last line (the tail) is tokenized from the state each time
//!   and its state never saved. A text that doesn't start with the prefix, or
//!   a changed language, starts the key again under a new generation, and
//!   whatever a job in flight returns for the old one is dropped.
//! - **One job at a time**: a job takes everything wanted at its start,
//!   longest-waiting key first, up to [`BUDGET`] bytes of source (a large
//!   block is taken a slice of lines at a time), and what is left or arrived
//!   meanwhile is the next job.
//! - **Bounded**: the cache holds at most [`CACHE_BYTES`] of text, spans and
//!   states. What is not shown goes first, and a shown key takes room only
//!   from keys that are not shown.
//! - **A block's time**: a text that costs [`TOTAL_TIME`] more than an
//!   ordinary one of its size is cut, and stays cut however it comes back
//!   (rewritten, evicted, scrolled to). What it costs is judged by the text
//!   ([`over`]): the processor time its jobs took and the bytes they read,
//!   never the time that passed, so a busy machine cuts nothing. The clock is
//!   a value ([`Clock`]). There is no limit on a zone's blocks together: the
//!   turns (`turns.rs`) keep one zone from holding up another.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use brindle_ui::{CodeHighlight, CodeSpan};

use super::engine::{self, Cut, Grammars, MAX_BYTES, Output, Resume, Work};
use super::language::Language;
use crate::agent::transcript::{AttachmentId, EntryId, ThreadId};

/// A job ends after this long, between two lines, with what it has: the
/// others waiting for the app's one job get their turn. The one limit that
/// goes by the time that passes, because what waits for the turn does; it
/// cuts nothing.
pub const SLICE: Duration = Duration::from_millis(250);

/// A text that costs this much more than an ordinary one of its size
/// ([`over`]) is not highlighted any more, however it is streamed.
pub const TOTAL_TIME: Duration = Duration::from_secs(2);

/// The most processor time an ordinary text takes for each of its bytes.
/// Measured in release over 3,600 files in 16 languages: 0.2 to 1.5
/// microseconds, 2.7 at worst with three busy threads for each processor
/// (a shared core does less in the same processor time). The slowest hostile
/// lines take 45 to 75. An unoptimized build takes up to about 15.
const ORDINARY_PER_BYTE: Duration = Duration::from_micros(8);

/// What reading a piece costs whatever its size: the state is copied and
/// measured, so a text streamed a few bytes at a time is still ordinary.
const ORDINARY_PER_READ: Duration = Duration::from_micros(500);

/// What a piece of `read` bytes that took `worked` of a processor's time cost
/// more than an ordinary text would have: nothing for real code, on a busy
/// machine too, and nearly all of it for a hostile line.
pub fn over(worked: Duration, read: usize) -> Duration {
    worked.saturating_sub(ordinary(read))
}

/// The most an ordinary piece of `read` bytes costs.
fn ordinary(read: usize) -> Duration {
    ORDINARY_PER_BYTE.saturating_mul(u32::try_from(read).unwrap_or(u32::MAX)).saturating_add(ORDINARY_PER_READ)
}

/// The two times a job goes by, as values: the shell's reads the system
/// (`clock.rs`), a test's says what it likes.
pub trait Clock {
    /// How long ago the job began.
    fn elapsed(&self) -> Duration;
    /// How much processor time the thread that runs the job has used. It
    /// doesn't grow while other programs have the processor, so the
    /// difference between two readings is the text's cost and not the
    /// machine's load.
    fn worked(&self) -> Duration;
}

/// A job takes at most this many bytes of source (a whole line over it is
/// still taken, if it comes first): what the background thread does in one
/// go, so a fast stream coalesces into a few jobs.
pub const BUDGET: usize = 64 * 1024;

/// A zone's cache holds at most this many bytes of text, spans and states.
/// Drawing a key copies its text and spans once, and the copy is counted from
/// the start, so a draw takes nothing that wasn't there and puts nothing out.
pub const CACHE_BYTES: usize = 16 * 1024 * 1024;

/// What a saved parse state counts for, besides half its weight (the debug
/// text the weight measures is about twice the state's bytes).
const RESUME_BASE: usize = 1024;

/// A zone's cache holds at most this many keys: a message of thousands of
/// one-line fences is held to the ones that fit, the shown first.
pub const MAX_KEYS: usize = 2_000;

/// How many keys the cache remembers after forgetting them ([`Past`]). A
/// full ledger forgets the ones that cost least, so a cut block gets its two
/// seconds again only once this many other blocks have been cut too, which
/// takes more than two hours of a processor.
pub const LEDGER_KEYS: usize = 4_096;

/// The ledger is cut back to [`LEDGER_KEYS`] when it is this much over: a
/// sort for many keys, not a search for each.
const LEDGER_SLACK: usize = 512;

/// What an entry counts for beside its text, spans and state.
const ENTRY_BASE: usize = 512;

/// Which side of a hunk a diff's text is: a removed line and an added one are
/// different versions, tokenized apart (design decision 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// The context and removed lines of a hunk, in order.
    Old,
    /// The context and added lines of a hunk, in order.
    New,
}

/// Which of a zone's logs an entry's number is of, and where it is drawn: a
/// number means its own in each log, so a key names the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum List {
    /// The main conversation.
    Main,
    /// A subagent's own conversation.
    Subagent(ThreadId),
    /// A subagent's pending request, drawn in the main conversation: its
    /// parts are numbered by the request, where the subagent's own
    /// conversation numbers them by the call.
    Ask(ThreadId),
}

/// A code text a zone highlights, named so that it stays the same while the
/// text grows and the list around it changes. A closed set (`types R2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CodeKey {
    /// A fenced block at the top level of a message: `start` is the part's
    /// start in the message's source, which stays put while the message
    /// grows after it.
    Message { list: List, entry: EntryId, start: usize },
    /// The `index`th code block, in document order, inside a list or quote
    /// part, or a thought.
    Nested { list: List, entry: EntryId, start: usize, index: usize },
    /// A fenced block in a tool call's text item (its `start` is 0: the
    /// item's rendered blocks carry none).
    ToolText { list: List, entry: EntryId, item: usize, start: usize, index: usize },
    /// One side of one hunk of a tool call's diff item: its sheet and its
    /// permission request's cut copy share it, as they share its text.
    Diff { list: List, entry: EntryId, item: usize, hunk: usize, side: Side },
    /// An opened text attachment.
    Attachment { id: AttachmentId },
}

/// One thing to highlight: the key, its language and its text as it is now.
#[derive(Clone, Copy, Debug)]
pub struct Want<'a> {
    pub key: CodeKey,
    pub language: Language,
    pub text: &'a str,
}

/// How far a key's highlight has got, for the dump and the tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Nothing is wanted for it: drawn plain.
    Plain,
    /// A job is due or running, or the text has moved since the last one.
    Pending,
    /// Highlighted to the end of the text.
    Done,
    /// Highlighted up to a bound; the rest is plain.
    Cut(Cut),
}

impl State {
    /// The dump's word: `plain`, `pending`, `done` or `cut`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Pending => "pending",
            Self::Done => "done",
            Self::Cut(_) => "cut",
        }
    }
}

/// One key's slice of a job.
#[derive(Clone, Debug)]
pub struct Item {
    key: CodeKey,
    generation: u64,
    work: Work,
}

/// What a zone's background thread runs: the pieces of the texts to
/// tokenize, in order.
#[derive(Clone, Debug)]
pub struct Job {
    /// Which job it is: a result of another is not this one's.
    id: u64,
    items: Vec<Item>,
    /// Set by the cache when the zone no longer wants its result (it closed,
    /// or a text it holds moved on): the job ends between two lines.
    stop: Arc<AtomicBool>,
}

impl Job {
    /// How many bytes of source it holds.
    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        self.items.iter().map(|item| item.work.text.len()).sum()
    }

    /// Run it, on whichever thread calls this: every item tokenized in turn,
    /// until its [`SLICE`] is over or it is told to stop, between two lines;
    /// what it did not get to is the next job's. `clock` began with the job
    /// and is of the thread that calls this.
    pub fn run(self, grammars: &Grammars, clock: &dyn Clock) -> Finished {
        let stop = self.stop;
        let mut go_on = || !stop.load(Ordering::Acquire) && clock.elapsed() < SLICE;
        let mut before = clock.worked();
        let done = self
            .items
            .into_iter()
            .map(|item| {
                let output = engine::tokenize_while(grammars, &item.work, &mut go_on);
                let now = clock.worked();
                let worked = now.saturating_sub(before);
                before = now;
                Ran { item, output, worked }
            })
            .collect();
        Finished { job: self.id, done }
    }

    /// Whether it was told to stop.
    #[cfg(test)]
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}

/// One item of a job, run: what came of it, and the processor time it took.
#[derive(Debug)]
struct Ran {
    item: Item,
    output: Output,
    worked: Duration,
}

/// A [`Job`]'s results, for [`HighlightCache::settle`].
#[derive(Debug)]
pub struct Finished {
    job: u64,
    done: Vec<Ran>,
}

/// What a test's [`HighlightCache::apply`] did: a result taken and the next
/// job made at once, as a cache with nobody else waiting would.
#[cfg(test)]
#[derive(Debug)]
pub struct Applied {
    /// Whether anything drawn changed: a span, a tail, or a key's state.
    pub changed: bool,
    /// The job to run next, if more is wanted.
    pub next: Option<Job>,
}

/// How much of the cache is taken, as bytes and keys: by all its keys, and by
/// the ones shown, whose room no other key may take.
#[derive(Clone, Copy, Debug, Default)]
struct Filled {
    all: (usize, usize),
    shown: (usize, usize),
}

impl Filled {
    fn add(&mut self, bytes: usize, shown: bool) {
        self.all = (self.all.0 + bytes, self.all.1 + 1);
        if shown {
            self.shown = (self.shown.0 + bytes, self.shown.1 + 1);
        }
    }
}

/// What the cache remembers of a key that it holds no more.
#[derive(Clone, Copy, Debug, Default)]
struct Past {
    /// What its jobs cost more than an ordinary text's: a block that comes
    /// back goes on from it.
    over: Duration,
    /// What the key took of the cache when it was put out: it comes back
    /// only where there is room for that, not to be tokenized and put out
    /// again.
    cost: usize,
}

/// One key's highlight so far.
#[derive(Debug)]
struct Entry {
    generation: u64,
    language: Language,
    /// The text as last wanted, cut at [`MAX_BYTES`] and a byte: the engine
    /// needs no more to see it is over the bound.
    wanted: String,
    /// The text the spans are over: the done lines and the tail.
    covered: String,
    /// The offset after the last whole line that is done.
    done_to: usize,
    /// How many lines are done.
    lines: usize,
    /// The spans of the done lines.
    spans: Vec<CodeSpan>,
    /// The spans of the tail, which the next job redoes.
    tail: Vec<CodeSpan>,
    /// The state after the done lines; `None` at the start and after a cut.
    resume: Option<Resume>,
    cut: Option<Cut>,
    /// What its jobs cost more than an ordinary text's ([`over`]):
    /// [`TOTAL_TIME`] of it cuts the text.
    over: Duration,
    /// When the key was taken in: of the keys shown, the ones that came last
    /// go first when they don't all fit, so what is coloured stays so.
    taken_in: u64,
    /// When it last had work to do and hadn't done it: the order jobs take
    /// keys in (smaller is older).
    waiting_since: u64,
    /// Whether it is in the job that is running.
    running: bool,
    /// Where in the wanted text the job that is running reads to.
    reading: usize,
    /// Whether its code is in view or in a sheet ([`HighlightCache::show`]):
    /// a job takes the shown keys before the others.
    shown: bool,
    /// When it was last wanted or drawn: the order eviction takes keys in.
    used: Cell<u64>,
    /// The highlight last built for a shown text, so a draw that finds the
    /// same text again clones it.
    built: RefCell<Option<CodeHighlight>>,
}

impl Entry {
    fn new(generation: u64, language: Language, used: u64) -> Self {
        Self {
            generation,
            language,
            wanted: String::new(),
            covered: String::new(),
            done_to: 0,
            lines: 0,
            spans: Vec::new(),
            tail: Vec::new(),
            resume: None,
            cut: None,
            over: Duration::ZERO,
            taken_in: used,
            waiting_since: used,
            running: false,
            reading: 0,
            shown: false,
            used: Cell::new(used),
            built: RefCell::new(None),
        }
    }

    /// Whether there is nothing left to tokenize: the cover reaches the
    /// wanted text, or a bound ended the highlight.
    /// A wanted text that is a prefix of the cover (a closing fence's first
    /// backticks were the code's last line, and are gone) is settled: the
    /// cover is drawn clipped to it.
    fn settled(&self) -> bool {
        self.cut.is_some() || self.covered.starts_with(&self.wanted)
    }

    /// What it counts for against [`CACHE_BYTES`].
    fn cost(&self) -> usize {
        let spans = (self.spans.len() + self.tail.len()) * std::mem::size_of::<CodeSpan>();
        let state = self.resume.as_ref().map_or(0, |resume| RESUME_BASE + resume.weight() / 2);
        // The highlight built for a draw holds the shown text and its spans
        // again, whether it has been drawn yet or not.
        let built = if spans == 0 { 0 } else { self.wanted.len() + spans };
        ENTRY_BASE + self.wanted.len() + self.covered.len() + spans + state + built
    }

    /// Forget what was tokenized: the text no longer starts with it.
    /// What it has cost stays: a text rewritten from the start is not a new
    /// one.
    fn restart(&mut self, generation: u64, language: Language, waiting_since: u64) {
        let used = self.used.get();
        let (wanted, shown, over, taken_in) = (std::mem::take(&mut self.wanted), self.shown, self.over, self.taken_in);
        *self = Self::new(generation, language, used);
        self.wanted = wanted;
        self.shown = shown;
        self.over = over;
        self.taken_in = taken_in;
        self.waiting_since = waiting_since;
    }

    /// A text that has used its time and has more to tokenize is cut, whether
    /// the rest arrives as a piece, a rewrite or a key forgotten and wanted
    /// again: what it has stays coloured. Whether it was cut now.
    fn cut_if_over(&mut self) -> bool {
        if self.settled() || self.running || self.over < TOTAL_TIME {
            return false;
        }
        self.cut_for_time();
        true
    }

    /// Ends highlighting for good, keeping the colours of the lines done
    /// (and the tail's only while the text is settled: it is dropped here,
    /// since a cut text's tail is plain).
    fn cut_for_time(&mut self) {
        self.cut = Some(Cut::Time);
        self.resume = None;
        self.tail.clear();
        let done_to = self.done_to;
        truncate_at(&mut self.covered, done_to);
        *self.built.borrow_mut() = None;
    }
}

/// A zone's highlights.
#[derive(Debug)]
pub struct HighlightCache {
    entries: HashMap<CodeKey, Entry>,
    /// Counts events: the generations of keys, the order they began waiting,
    /// and what was last drawn.
    clock: Cell<u64>,
    /// The job that is out, if one is: no other is started until it comes back.
    in_flight: Option<u64>,
    /// The flag of the job that is out ([`Job::stop`]).
    stop: Option<Arc<AtomicBool>>,
    /// What keys that were forgotten had cost, so a block that is paged out
    /// and shown again, or evicted and wanted again, goes on from there.
    ledger: HashMap<CodeKey, Past>,
    /// The keys shown, as [`HighlightCache::show`] last said.
    shown_keys: HashSet<CodeKey>,
    /// How many jobs have been made.
    jobs: u64,
    limit: usize,
}

impl Default for HighlightCache {
    fn default() -> Self {
        Self::new()
    }
}

impl HighlightCache {
    pub fn new() -> Self {
        Self::with_limit(CACHE_BYTES)
    }

    /// A cache holding at most `limit` bytes.
    pub fn with_limit(limit: usize) -> Self {
        Self { entries: HashMap::new(), clock: Cell::new(0), in_flight: None, stop: None, ledger: HashMap::new(), shown_keys: HashSet::new(), jobs: 0, limit }
    }

    /// Another session's log took the zone's place: its entries take the same
    /// numbers, so every key and what is remembered of it is forgotten, and
    /// the job that is out ends and is dropped.
    pub fn start_over(&mut self) {
        self.stop_job();
        // The jobs go on being counted: a result still to come is of none of
        // the new log's.
        *self = Self { jobs: self.jobs, ..Self::with_limit(self.limit) };
    }

    /// Remember what a key that is going cost.
    fn remember(&mut self, key: CodeKey, past: Past) {
        if past.over.is_zero() && past.cost == 0 {
            return;
        }
        self.ledger.insert(key, past);
        if self.ledger.len() > LEDGER_KEYS + LEDGER_SLACK {
            // The ones that cost least are forgotten.
            let mut costs: Vec<(Duration, CodeKey)> = self.ledger.iter().map(|(key, past)| (past.over, *key)).collect();
            costs.sort_unstable_by_key(|(over, _)| *over);
            for (_, key) in costs.iter().take(self.ledger.len() - LEDGER_KEYS) {
                self.ledger.remove(key);
            }
        }
    }

    /// Count what a job cost `key`, whatever came of the job: a text that was
    /// rewritten, or forgotten, while its job ran cost it all the same.
    fn charge(&mut self, key: CodeKey, over: Duration) {
        match self.entries.get_mut(&key) {
            Some(entry) => entry.over += over,
            None => {
                let mut past = self.ledger.get(&key).copied().unwrap_or_default();
                past.over += over;
                self.remember(key, past);
            }
        }
    }

    /// Tell the job that is out to end between two lines: its zone is
    /// closing, or its result is no longer wanted. The result is dropped or
    /// applied as far as it got, as it stands.
    pub fn stop_job(&self) {
        if let Some(stop) = &self.stop {
            stop.store(true, Ordering::Release);
        }
    }

    /// The flag that tells the job that is out to stop.
    #[cfg(test)]
    pub fn stop_flag(&self) -> Option<Arc<AtomicBool>> {
        self.stop.clone()
    }

    fn tick(&self) -> u64 {
        let now = self.clock.get() + 1;
        self.clock.set(now);
        now
    }

    /// Say what code the zone shows now. A key that is new, whose text
    /// grew, whose prefix changed or whose language changed has work to do;
    /// the job to start for it is returned, unless one is already out (then
    /// [`HighlightCache::apply`] returns it). A key not named here keeps
    /// what it has until [`HighlightCache::retain`] drops it.
    #[cfg(test)]
    pub fn want(&mut self, wants: &[Want]) -> Option<Job> {
        self.note(wants);
        self.next_job()
    }

    /// [`HighlightCache::want`] without starting a job: what the zone shows
    /// is recorded, and the shell asks for a turn ([`HighlightCache::has_work`])
    /// and takes the job with [`HighlightCache::job`] when it has it, so one
    /// job runs at a time in the whole app and a job is made from the text
    /// as it is then, never from text that moved on while it waited.
    pub fn note(&mut self, wants: &[Want]) {
        let mut held = self.filled();
        for want in wants {
            let now = self.tick();
            let text = clip(want.text);
            let is_shown = self.shown_keys.contains(&want.key);
            if !self.entries.contains_key(&want.key) {
                // What the key cost before it was forgotten still counts.
                let past = self.ledger.get(&want.key).copied().unwrap_or_default();
                // A key the cache has no room for is not taken in: it would
                // be put out again, or put out what is drawn, and be read
                // for nothing. A key that is not shown takes free room; one
                // that is shown takes the room of those that are not too.
                let needs = past.cost.max(ENTRY_BASE + text.len());
                let (bytes, keys) = if is_shown { held.shown } else { held.all };
                if bytes + needs > self.limit || keys >= MAX_KEYS {
                    continue;
                }
                held.add(needs, is_shown);
                self.ledger.remove(&want.key);
                let mut entry = Entry::new(now, want.language, now);
                entry.over = past.over;
                entry.shown = is_shown;
                self.entries.insert(want.key, entry);
            }
            let Some(entry) = self.entries.get_mut(&want.key) else { continue };
            // The text goes on from what is done, or is a prefix of what
            // the cover holds: both keep the key as it is.
            let continues = entry.language == want.language
                && (entry.covered.get(..entry.done_to).is_some_and(|done| text.starts_with(done)) || entry.covered.starts_with(text));
            // What a job out is reading for it is no longer wanted: the text
            // is not the one it started from, up to where the job reads.
            let reading = entry.reading;
            let moved_on = entry.running && (!continues || text.get(..reading) != entry.wanted.get(..reading));
            if !continues {
                entry.restart(now, want.language, now);
            }
            if entry.wanted != text {
                entry.wanted.clear();
                entry.wanted.push_str(text);
            }
            // A settled key that has something new to do starts waiting now.
            if !entry.settled() && entry.running_free() {
                entry.waiting_since = entry.waiting_since.min(now);
            }
            entry.cut_if_over();
            if moved_on {
                self.stop_job();
            }
        }
        self.evict();
    }

    /// Whether a job could be made now: no job is out, and some key has text
    /// to tokenize.
    pub fn has_work(&self) -> bool {
        self.in_flight.is_none() && self.entries.values().any(|entry| !entry.settled() && !entry.running)
    }

    /// Whether a key that is shown has text to tokenize: the zone's work is
    /// then what the person is looking at, and takes its turn before the
    /// work of zones that show nothing of it.
    pub fn shown_waiting(&self) -> bool {
        self.entries.values().any(|entry| entry.shown && !entry.settled())
    }

    /// The job for what is waiting, unless one is out: the shown keys
    /// first, then the key waiting longest, up to [`BUDGET`] bytes.
    pub fn job(&mut self) -> Option<Job> {
        self.next_job()
    }

    /// Say which keys are in view (or in a sheet): a job takes their text
    /// before the other keys'. Every other key is not shown.
    pub fn show(&mut self, shown: &HashSet<CodeKey>) {
        for (key, entry) in &mut self.entries {
            entry.shown = shown.contains(key);
        }
        self.shown_keys.clone_from(shown);
    }

    /// Whether it holds `key`.
    pub fn holds(&self, key: &CodeKey) -> bool {
        self.entries.contains_key(key)
    }

    /// Take a job's results: each key's spans, tail and state, unless the
    /// key is gone or began again meanwhile, or its text is no longer the
    /// one the job read (then it begins again). Returns the keys that are
    /// drawn otherwise now: a span, a tail or a state changed, or the key was
    /// put out to make room.
    pub fn settle(&mut self, finished: Finished) -> HashSet<CodeKey> {
        let mut changed = HashSet::new();
        // A result of a job that was abandoned is not the job that is out.
        if self.in_flight != Some(finished.job) {
            return changed;
        }
        self.in_flight = None;
        self.stop = None;
        for Ran { item, output, worked } in finished.done {
            let (base, end) = (item.work.base, output.tail_end);
            let consumed = end.saturating_sub(base);
            self.charge(item.key, over(worked, consumed));
            let Some(entry) = self.entries.get_mut(&item.key) else { continue };
            if entry.generation != item.generation {
                if entry.cut_if_over() {
                    changed.insert(item.key);
                }
                continue;
            }
            entry.running = false;
            // The job read the text as it was; it counts only if the text still has those bytes there.
            let same = base == entry.done_to
                && end <= entry.wanted.len()
                && item.work.text.get(..consumed).is_some_and(|read| entry.wanted.get(base..end) == Some(read));
            if !same {
                let now = self.clock.get() + 1;
                self.clock.set(now);
                let (language, coloured) = (entry.language, !entry.spans.is_empty() || !entry.tail.is_empty());
                entry.restart(now, language, now);
                if entry.cut_if_over() || coloured {
                    changed.insert(item.key);
                }
                continue;
            }
            let before = (entry.settled(), entry.cut);
            let stopped = output.stopped;
            let mut differs = !output.spans.is_empty() || output.tail != entry.tail;
            truncate_at(&mut entry.covered, entry.done_to);
            entry.covered.push_str(entry.wanted.get(base..end).unwrap_or_default());
            entry.spans.extend(output.spans);
            entry.tail = output.tail;
            entry.done_to = output.end;
            entry.lines = output.lines;
            entry.resume = output.resume;
            entry.cut = output.cut;
            // The tail of a cut is not covered: the cover ends where the lines do.
            if entry.cut.is_some() {
                truncate_at(&mut entry.covered, output.tail_end);
            }
            entry.cut_if_over();
            // A job that was told to stop leaves the rest of the text to the
            // next one, behind the others that wait.
            if stopped {
                entry.waiting_since = self.clock.get() + 1;
                self.clock.set(entry.waiting_since);
            }
            differs |= before != (entry.settled(), entry.cut);
            if differs {
                // What was built for a draw is over the old cover.
                *entry.built.borrow_mut() = None;
                changed.insert(item.key);
            }
        }
        changed.extend(self.evict());
        changed
    }

    /// [`HighlightCache::settle`], and the next job.
    #[cfg(test)]
    pub fn apply(&mut self, finished: Finished) -> Applied {
        if self.in_flight != Some(finished.job) {
            return Applied { changed: false, next: None };
        }
        let changed = !self.settle(finished).is_empty();
        Applied { changed, next: self.next_job() }
    }

    /// Forget a job that will never come back (its task was dropped), so the
    /// next [`HighlightCache::want`] can start another.
    #[cfg(test)]
    pub fn abandon(&mut self) {
        self.stop_job();
        self.stop = None;
        self.in_flight = None;
        for entry in self.entries.values_mut() {
            entry.running = false;
        }
    }

    /// The highlight of `text` for `key`: the spans of the cover, if `text`
    /// starts with the text they are over (a text that grew since, or a key
    /// that isn't wanted, has what there is, and the rest draws plain).
    /// `None` when nothing is highlighted yet, or `text` is not the key's.
    /// Marks the key drawn.
    pub fn get(&self, key: &CodeKey, text: &str) -> Option<CodeHighlight> {
        let entry = self.entries.get(key)?;
        entry.used.set(self.tick());
        if entry.spans.is_empty() && entry.tail.is_empty() {
            return None;
        }
        let longer = text.starts_with(&entry.covered);
        if !longer && !entry.covered.starts_with(text) {
            return None;
        }
        if let Some(built) = entry.built.borrow().as_ref().filter(|built| built.text().as_str() == text) {
            return Some(built.clone());
        }
        // A text shorter than the cover has the cover's spans clipped to it.
        let spans = entry.spans.iter().chain(&entry.tail).filter(|(range, _)| longer || range.start < text.len()).map(|(range, token)| {
            (range.start..if longer { range.end } else { range.end.min(text.len()) }, *token)
        });
        let built = CodeHighlight::new(text.to_string(), spans)?;
        *entry.built.borrow_mut() = Some(built.clone());
        Some(built)
    }

    /// How far `key`'s highlight of `text` has got (the dump's `state=`).
    pub fn state(&self, key: &CodeKey, text: &str) -> State {
        let Some(entry) = self.entries.get(key) else { return State::Plain };
        if let Some(cut) = entry.cut {
            return State::Cut(cut);
        }
        // Done when the cover is the text shown.
        if entry.wanted == text && entry.settled() { State::Done } else { State::Pending }
    }

    /// Keep only the keys in `keep`: a key whose block left the zone, or was
    /// replaced, is forgotten, and a job's result for it will be dropped.
    pub fn retain(&mut self, keep: &HashSet<CodeKey>) {
        // A job reading a key that goes has nothing to do for it.
        if self.entries.iter().any(|(key, entry)| entry.running && !keep.contains(key)) {
            self.stop_job();
        }
        let gone: Vec<(CodeKey, Past)> = self
            .entries
            .iter()
            .filter(|(key, _)| !keep.contains(key))
            .map(|(key, entry)| (*key, Past { over: entry.over, cost: 0 }))
            .collect();
        self.entries.retain(|key, _| keep.contains(key));
        for (key, past) in gone {
            self.remember(key, past);
        }
    }

    /// How many keys it holds.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// What it holds, in bytes: the figure [`CACHE_BYTES`] bounds.
    pub fn bytes(&self) -> usize {
        self.entries.values().map(Entry::cost).sum()
    }

    /// What it holds, of all its keys and of the shown ones.
    fn filled(&self) -> Filled {
        let mut filled = Filled::default();
        for entry in self.entries.values() {
            filled.add(entry.cost(), entry.shown);
        }
        filled
    }

    /// Drop keys until it fits its bytes and its number of keys, and give the
    /// ones dropped: the keys not shown first, the longest since drawn before
    /// the others, then the shown ones, the last to come before the others,
    /// so of shown code that doesn't fit, what is coloured stays so. One
    /// pass: the order is made once, not looked for again for each key
    /// dropped.
    fn evict(&mut self) -> Vec<CodeKey> {
        let mut dropped = Vec::new();
        let mut total = self.bytes();
        if total <= self.limit && self.entries.len() <= MAX_KEYS {
            return dropped;
        }
        let rank = |entry: &Entry| if entry.shown { (true, u64::MAX - entry.taken_in) } else { (false, entry.used.get()) };
        let mut order: Vec<((bool, u64), CodeKey)> = self.entries.iter().map(|(key, entry)| (rank(entry), *key)).collect();
        order.sort_unstable_by_key(|(rank, _)| *rank);
        for (_, key) in order {
            if (total <= self.limit && self.entries.len() <= MAX_KEYS) || self.entries.len() <= 1 {
                break;
            }
            if let Some(gone) = self.entries.remove(&key) {
                let cost = gone.cost();
                total = total.saturating_sub(cost);
                if gone.running {
                    self.stop_job();
                }
                self.remember(key, Past { over: gone.over, cost });
                dropped.push(key);
            }
        }
        dropped
    }

    /// The job for what is waiting, if no job is out: the keys with work, the
    /// one waiting longest first, each from where its done lines end, up to
    /// [`BUDGET`] bytes.
    fn next_job(&mut self) -> Option<Job> {
        if self.in_flight.is_some() {
            return None;
        }
        let mut waiting: Vec<(bool, u64, CodeKey)> = self
            .entries
            .iter()
            .filter(|(_, entry)| !entry.settled() && !entry.running)
            .map(|(key, entry)| (!entry.shown, entry.waiting_since, *key))
            .collect();
        waiting.sort_by_key(|(hidden, since, _)| (*hidden, *since));
        let mut items = Vec::new();
        let mut bytes = 0;
        for (_, _, key) in waiting {
            let Some(entry) = self.entries.get_mut(&key) else { continue };
            let rest = entry.wanted.get(entry.done_to..).unwrap_or_default();
            let room = BUDGET.saturating_sub(bytes);
            let slice = if rest.len() <= room {
                rest
            } else {
                // Whole lines that fit; the first line of a job always goes in. The
                // newline is looked for among the bytes: `room` may fall inside a
                // character, and a newline's index is always a boundary.
                let fits = rest.as_bytes().get(..room).and_then(|head| head.iter().rposition(|byte| *byte == b'\n'));
                match fits {
                    Some(newline) => rest.get(..=newline).unwrap_or_default(),
                    None if items.is_empty() => rest.find('\n').and_then(|newline| rest.get(..=newline)).unwrap_or(rest),
                    None => break,
                }
            };
            if slice.is_empty() {
                continue;
            }
            bytes += slice.len();
            entry.running = true;
            entry.reading = entry.done_to + slice.len();
            items.push(Item {
                key,
                generation: entry.generation,
                work: Work {
                    language: entry.language,
                    text: slice.to_string(),
                    base: entry.done_to,
                    lines_before: entry.lines,
                    spans_before: entry.spans.len(),
                    resume: entry.resume.clone(),
                },
            });
            if bytes >= BUDGET {
                break;
            }
        }
        if items.is_empty() {
            return None;
        }
        self.jobs += 1;
        self.in_flight = Some(self.jobs);
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Some(stop.clone());
        Some(Job { id: self.jobs, items, stop })
    }
}

impl Entry {
    /// Whether it is not in the job that is out.
    fn running_free(&self) -> bool {
        !self.running
    }
}

/// `text` cut to `len` bytes, or to the character boundary below it: never a
/// panic on a length inside a character.
fn truncate_at(text: &mut String, len: usize) {
    let mut len = len.min(text.len());
    while !text.is_char_boundary(len) {
        len -= 1;
    }
    text.truncate(len);
}

/// `text` cut to one byte past [`MAX_BYTES`], on a char boundary: the engine
/// stops at the bound, and a text of any size costs no more to hold.
fn clip(text: &str) -> &str {
    if text.len() <= MAX_BYTES + 1 {
        return text;
    }
    let mut end = MAX_BYTES + 1;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use brindle_ui::CodeToken;

    fn key(n: u64) -> CodeKey {
        CodeKey::Message { list: List::Main, entry: EntryId(n), start: 0 }
    }

    /// A job answered by a fake engine: each whole line's first byte is a
    /// keyword span, the tail's too, and the state is the line count.
    fn answer(job: Job) -> Finished {
        let id = job.id;
        let done = job
            .items
            .into_iter()
            .map(|item| {
                let mut output = Output { end: item.work.base, lines: item.work.lines_before, tail_end: item.work.base, ..Output::default() };
                let mut at = 0;
                while at < item.work.text.len() {
                    let rest = &item.work.text[at..];
                    let start = item.work.base + at;
                    match rest.find('\n') {
                        Some(newline) => {
                            output.spans.push((start..start + 1, CodeToken::Keyword));
                            output.lines += 1;
                            at += newline + 1;
                            output.end = item.work.base + at;
                            output.tail_end = output.end;
                        }
                        None => {
                            output.tail.push((start..start + 1, CodeToken::String));
                            at = item.work.text.len();
                            output.tail_end = item.work.base + at;
                        }
                    }
                }
                Ran { item, output, worked: Duration::ZERO }
            })
            .collect();
        Finished { job: id, done }
    }

    /// A clock that goes by the lines read, as a job asks it before each: how
    /// long each takes on the machine as it is, and how much of a processor's
    /// time it takes. The first says how busy the machine is, the second what
    /// the text costs.
    struct Lines {
        read: Cell<u32>,
        elapsed: Duration,
        worked: Duration,
    }

    impl Lines {
        fn new(elapsed: Duration, worked: Duration) -> Self {
            Self { read: Cell::new(0), elapsed, worked }
        }

        /// One that stands still.
        fn still() -> Self {
            Self::new(Duration::ZERO, Duration::ZERO)
        }
    }

    impl Clock for Lines {
        /// Asked before each line, which is read if the slice isn't over.
        fn elapsed(&self) -> Duration {
            let elapsed = self.elapsed * self.read.get();
            if elapsed < SLICE {
                self.read.set(self.read.get() + 1);
            }
            elapsed
        }

        fn worked(&self) -> Duration {
            self.worked * self.read.get()
        }
    }

    fn want<'a>(key: CodeKey, text: &'a str) -> Want<'a> {
        Want { key, language: Language::Rust, text }
    }

    #[test]
    fn a_new_key_is_highlighted_by_one_job() {
        let mut cache = HighlightCache::new();
        let job = cache.want(&[want(key(1), "fn a() {}\nlet b;\n")]).expect("a job");
        assert_eq!(job.items.len(), 1);
        assert_eq!(job.items[0].work.base, 0);
        assert_eq!(job.items[0].work.text, "fn a() {}\nlet b;\n");
        assert_eq!(cache.state(&key(1), "fn a() {}\nlet b;\n"), State::Pending);
        let applied = cache.apply(answer(job));
        assert!(applied.changed);
        assert!(applied.next.is_none());
        let text = "fn a() {}\nlet b;\n";
        assert_eq!(cache.state(&key(1), text), State::Done);
        let highlight = cache.get(&key(1), text).expect("a highlight");
        assert_eq!(highlight.spans(), [(0..1, CodeToken::Keyword), (10..11, CodeToken::Keyword)]);
        assert_eq!(highlight.text().as_str(), text);
    }

    #[test]
    fn a_text_with_nothing_new_asks_for_nothing() {
        let mut cache = HighlightCache::new();
        let job = cache.want(&[want(key(1), "a\nb\n")]).unwrap();
        cache.apply(answer(job));
        assert!(cache.want(&[want(key(1), "a\nb\n")]).is_none());
        assert_eq!(cache.state(&key(1), "a\nb\n"), State::Done);
    }

    #[test]
    fn a_streaming_text_tokenizes_only_what_is_new_and_the_tail_again() {
        let mut cache = HighlightCache::new();
        let job = cache.want(&[want(key(1), "aa\nbb\ncc")]).unwrap();
        // Two whole lines and a tail, the tail from the start of its line.
        assert_eq!(job.items[0].work.text, "aa\nbb\ncc");
        cache.apply(answer(job));
        let text = "aa\nbb\ncc";
        assert_eq!(cache.get(&key(1), text).unwrap().spans(), [(0..1, CodeToken::Keyword), (3..4, CodeToken::Keyword), (6..7, CodeToken::String)]);
        // The tail grows: its line is read again from its start, nothing before it.
        let job = cache.want(&[want(key(1), "aa\nbb\ncccc")]).unwrap();
        assert_eq!(job.items[0].work.base, 6);
        assert_eq!(job.items[0].work.text, "cccc");
        assert_eq!(job.items[0].work.lines_before, 2);
        assert!(job.items[0].work.resume.is_none(), "the fake engine gave no state");
        cache.apply(answer(job));
        // The tail completes and more arrives: the finished line is saved, the new tail is not.
        let job = cache.want(&[want(key(1), "aa\nbb\ncccc\ndd")]).unwrap();
        assert_eq!(job.items[0].work.base, 6);
        assert_eq!(job.items[0].work.text, "cccc\ndd");
        let applied = cache.apply(answer(job));
        assert!(applied.changed);
        let text = "aa\nbb\ncccc\ndd";
        let spans = cache.get(&key(1), text).unwrap();
        assert_eq!(
            spans.spans(),
            [(0..1, CodeToken::Keyword), (3..4, CodeToken::Keyword), (6..7, CodeToken::Keyword), (11..12, CodeToken::String)]
        );
        // The next growth restarts from the line after `cccc`, not from the start.
        let job = cache.want(&[want(key(1), "aa\nbb\ncccc\ndd\n")]).unwrap();
        assert_eq!(job.items[0].work.base, 11);
        assert_eq!(job.items[0].work.lines_before, 3);
    }

    #[test]
    fn a_draw_before_a_job_returns_has_what_there_was() {
        let mut cache = HighlightCache::new();
        let job = cache.want(&[want(key(1), "aa\nbb\n")]).unwrap();
        cache.apply(answer(job));
        // The text grew; the job isn't done: the old spans over the new text.
        let _job = cache.want(&[want(key(1), "aa\nbb\ncc\n")]).unwrap();
        let shown = cache.get(&key(1), "aa\nbb\ncc\n").unwrap();
        assert_eq!(shown.spans(), [(0..1, CodeToken::Keyword), (3..4, CodeToken::Keyword)]);
        assert_eq!(shown.text().as_str(), "aa\nbb\ncc\n");
        assert_eq!(cache.state(&key(1), "aa\nbb\ncc\n"), State::Pending);
        // Another text than the key's has none.
        assert!(cache.get(&key(1), "xx\nbb\ncc\n").is_none());
        assert!(cache.get(&key(2), "aa\n").is_none());
    }

    #[test]
    fn a_changed_prefix_starts_the_key_again_and_a_stale_result_is_dropped() {
        let mut cache = HighlightCache::new();
        let job = cache.want(&[want(key(1), "aa\nbb\n")]).unwrap();
        let stale = answer(job);
        // While the job is out the text is rewritten.
        assert!(cache.want(&[want(key(1), "zz\nbb\nxx\n")]).is_none(), "one job at a time");
        let applied = cache.apply(stale);
        assert!(!applied.changed, "a result for text that is gone changes nothing");
        // The key starts again from the top, and the job comes back as `next`.
        let next = applied.next.expect("the rewritten text is next");
        assert_eq!(next.items[0].work.base, 0);
        assert_eq!(next.items[0].work.text, "zz\nbb\nxx\n");
        assert!(cache.get(&key(1), "zz\nbb\nxx\n").is_none());
        cache.apply(answer(next));
        assert_eq!(cache.state(&key(1), "zz\nbb\nxx\n"), State::Done);
        // A new prefix after a result was applied starts the key over as well.
        let job = cache.want(&[want(key(1), "yy\nbb\nxx\n")]).unwrap();
        assert_eq!(job.items[0].work.base, 0);
        assert_eq!(job.items[0].work.lines_before, 0);
    }

    #[test]
    fn a_result_for_a_generation_that_moved_on_is_dropped() {
        let mut cache = HighlightCache::new();
        let job = cache.want(&[want(key(1), "aa\n")]).unwrap();
        let stale = answer(job);
        cache.abandon();
        // Another language: the key begins a new generation.
        let job = cache.want(&[Want { key: key(1), language: Language::Python, text: "aa\n" }]).unwrap();
        assert_eq!(job.items[0].work.language, Language::Python);
        let applied = cache.apply(stale);
        assert!(!applied.changed);
        assert!(applied.next.is_none(), "the job for the new generation is still out");
        assert_eq!(cache.state(&key(1), "aa\n"), State::Pending);
        // Its own result is taken.
        let applied = cache.apply(answer(job));
        assert!(applied.changed);
        assert_eq!(cache.state(&key(1), "aa\n"), State::Done);
    }

    #[test]
    fn a_text_edited_inside_the_job_is_not_taken() {
        let mut cache = HighlightCache::new();
        let job = cache.want(&[want(key(1), "aa\nbb\n")]).unwrap();
        let result = answer(job);
        // The prefix before the job's lines is unchanged, but the lines it read are not.
        cache.want(&[want(key(1), "aa\nxx\n")]);
        let applied = cache.apply(result);
        assert!(!applied.changed);
        let next = applied.next.expect("it is read again");
        assert_eq!(next.items[0].work.text, "aa\nxx\n");
    }

    #[test]
    fn a_job_takes_the_longest_waiting_key_first_within_the_budget() {
        let mut cache = HighlightCache::new();
        let big = "x\n".repeat(BUDGET / 2 / 2 + 10);
        let first = cache.want(&[want(key(1), "one\n")]).unwrap();
        // Another key arrives while the first job is out; so does a third, a large one.
        assert!(cache.want(&[want(key(2), &big), want(key(3), "three\n")]).is_none());
        cache.apply(answer(first));
        // (`apply` returned it as `next`; ask again through a second apply.)
        let mut cache = HighlightCache::new();
        let job = cache.want(&[want(key(2), &big), want(key(3), &big), want(key(4), "four\n")]).unwrap();
        // Key 2 waited longest and takes the first of the budget; key 3 the rest of it.
        let keys: Vec<CodeKey> = job.items.iter().map(|item| item.key).collect();
        assert_eq!(keys.first(), Some(&key(2)));
        assert!(job.bytes() <= BUDGET + 2, "{} bytes", job.bytes());
        assert!(job.items.iter().all(|item| item.work.text.ends_with('\n')));
    }

    #[test]
    fn a_block_over_the_budget_is_taken_a_slice_of_lines_at_a_time() {
        let mut cache = HighlightCache::new();
        let line = format!("{}\n", "y".repeat(99));
        let text = line.repeat(BUDGET * 3 / 100);
        let mut job = cache.want(&[want(key(1), &text)]).expect("a job");
        let mut slices = 0;
        loop {
            assert!(job.bytes() <= BUDGET, "{} bytes", job.bytes());
            assert_eq!(job.items[0].work.base % 100, 0, "a slice starts at a line");
            slices += 1;
            let applied = cache.apply(answer(job));
            match applied.next {
                Some(next) => job = next,
                None => break,
            }
        }
        assert!(slices >= 3, "{slices} slices");
        assert_eq!(cache.state(&key(1), &text), State::Done);
        assert_eq!(cache.get(&key(1), &text).unwrap().spans().len(), text.len() / 100);
    }

    #[test]
    fn a_line_longer_than_the_budget_still_goes_in_alone() {
        let mut cache = HighlightCache::new();
        let text = format!("{}\nb\n", "z".repeat(BUDGET + 5));
        let job = cache.want(&[want(key(1), &text)]).unwrap();
        assert_eq!(job.items[0].work.text.len(), BUDGET + 6);
    }

    #[test]
    fn the_oldest_waiting_key_goes_first() {
        let mut cache = HighlightCache::new();
        let big = format!("{}\n", "w".repeat(BUDGET - 1));
        let first = cache.want(&[want(key(1), "start\n")]).unwrap();
        assert!(cache.want(&[want(key(2), &big), want(key(3), &big)]).is_none());
        let applied = cache.apply(answer(first));
        let job = applied.next.unwrap();
        // The budget holds one of the two large ones: the first to be wanted.
        assert_eq!(job.items.len(), 1);
        assert_eq!(job.items[0].key, key(2));
        let applied = cache.apply(answer(job));
        let job = applied.next.unwrap();
        assert_eq!(job.items[0].key, key(3));
    }

    #[test]
    fn retain_forgets_the_rest_and_their_results_are_dropped() {
        let mut cache = HighlightCache::new();
        let job = cache.want(&[want(key(1), "a\n"), want(key(2), "b\n")]).unwrap();
        let result = answer(job);
        cache.retain(&HashSet::from([key(2)]));
        assert_eq!(cache.len(), 1);
        let applied = cache.apply(result);
        assert!(applied.changed);
        assert!(cache.get(&key(1), "a\n").is_none());
        assert!(cache.get(&key(2), "b\n").is_some());
        cache.retain(&HashSet::new());
        assert!(cache.is_empty());
    }

    /// Review S2: while the closing fence's first backticks have arrived they
    /// are the code's last line; when the third comes the text is a prefix of
    /// what was highlighted. The block keeps its colours and no job runs.
    #[test]
    fn a_text_that_ends_before_what_was_highlighted_keeps_its_colours_and_starts_no_job() {
        let mut cache = HighlightCache::new();
        let open = "fn a() {}\nfn b() {}\n``";
        cache.note(&[want(key(1), open)]);
        let job = cache.job().unwrap();
        assert!(!cache.settle(answer(job)).is_empty());
        let before = cache.get(&key(1), open).expect("coloured").spans().len();
        let closed = "fn a() {}\nfn b() {}";
        cache.note(&[want(key(1), closed)]);
        assert!(!cache.has_work(), "no job for a text that is a prefix of the cover");
        assert_eq!(cache.state(&key(1), closed), State::Done);
        let light = cache.get(&key(1), closed).expect("still coloured");
        assert_eq!(light.text().as_str(), closed);
        assert!(light.spans().len() >= 2 && light.spans().len() <= before);
        assert!(light.spans().iter().all(|(range, _)| range.end <= closed.len()));
        // And it goes on from there when the text grows past it again.
        let more = "fn a() {}\nfn b() {}\nfn c() {}\n";
        cache.note(&[want(key(1), more)]);
        let job = cache.job().expect("a new line is a job");
        assert_eq!(job.items[0].work.base, 20, "from the lines that are done");
    }

    /// Review S1: what is shown is spared by eviction, whatever its place in
    /// the list, and a key that was evicted is not added back (to be
    /// tokenized again) until it is shown.
    #[test]
    fn a_full_cache_spares_what_is_shown_and_does_not_add_back_what_is_not() {
        let text = |n: u64| format!("{}\n", "k".repeat(48 * 1024 + n as usize));
        let mut cache = HighlightCache::with_limit(480 * 1024);
        // The ones a person looks at are the first in the list.
        cache.show(&HashSet::from([key(1), key(2)]));
        let wants: Vec<_> = (1..=10).map(|n| (key(n), text(n))).collect();
        let notes = |cache: &mut HighlightCache| {
            let wanted: Vec<_> = wants.iter().map(|(key, text)| want(*key, text)).collect();
            cache.note(&wanted);
        };
        notes(&mut cache);
        let mut done = 0;
        while let Some(job) = cache.job() {
            done += job.items.len();
            cache.settle(answer(job));
        }
        assert!(done < 10, "the rest was not taken up: {done}");
        for n in [1, 2] {
            assert!(cache.get(&key(n), &wants[n as usize - 1].1).is_some(), "{n} is shown, so coloured");
        }
        // Wanted again with nothing changed: no key comes back, no job runs.
        notes(&mut cache);
        assert!(!cache.has_work(), "an evicted key is not tokenized again");
        // Shown, it is taken, and room is made from what is not shown.
        let late = HashSet::from([key(1), key(2), key(10)]);
        cache.show(&late);
        notes(&mut cache);
        assert!(cache.has_work());
        while let Some(job) = cache.job() {
            cache.settle(answer(job));
        }
        for n in [1, 2, 10] {
            assert!(cache.get(&key(n), &wants[n as usize - 1].1).is_some(), "{n} is shown, so coloured");
        }
    }

    /// Review S1: a message of many one-line fences holds only so many keys,
    /// and noting them is not quadratic in what it drops.
    #[test]
    fn many_fences_are_held_to_a_number_of_keys() {
        let mut cache = HighlightCache::new();
        let texts: Vec<String> = (0..30_000).map(|n| format!("a{n}\n")).collect();
        let wanted: Vec<_> = texts.iter().enumerate().map(|(n, text)| want(key(n as u64), text)).collect();
        cache.note(&wanted);
        assert!(cache.len() <= MAX_KEYS, "{}", cache.len());
        assert_ne!(cache.len(), 0);
    }

    #[test]
    fn the_least_recently_drawn_key_goes_first_when_it_is_full() {
        let text = "k\n".repeat(200);
        // Two keys of this size fit: each has 200 spans, counted twice.
        let limit = 24_000;
        let mut cache = HighlightCache::with_limit(limit);
        for n in 1..=3 {
            let job = cache.want(&[want(key(n), &text)]);
            if let Some(job) = job {
                cache.apply(answer(job));
            }
        }
        for n in 1..=3 {
            if let Some(job) = cache.want(&[want(key(n), &text)]) {
                cache.apply(answer(job));
            }
        }
        assert!(cache.bytes() <= limit, "{} bytes", cache.bytes());
        assert_eq!(cache.len(), 2);
        // A draw's copy is counted already.
        let before = cache.bytes();
        assert!((1..=3).filter(|n| cache.get(&key(*n), &text).is_some()).count() == 2 && cache.bytes() == before);
        // Drawing a key keeps it: the oldest by want, drawn last, outlives the newer.
        let mut cache = HighlightCache::with_limit(limit);
        for n in 1..=2 {
            let job = cache.want(&[want(key(n), &text)]).unwrap();
            cache.apply(answer(job));
        }
        assert!(cache.get(&key(1), &text).is_some());
        let job = cache.want(&[want(key(3), &text)]).unwrap();
        cache.apply(answer(job));
        assert!(cache.get(&key(1), &text).is_some(), "drawn last, so kept");
        assert!(cache.get(&key(2), &text).is_none(), "drawn least recently, so evicted");
    }

    #[test]
    fn a_text_over_the_bound_is_held_to_the_bound() {
        let mut cache = HighlightCache::new();
        let text = "q".repeat(MAX_BYTES * 3);
        cache.want(&[want(key(1), &text)]);
        assert!(cache.bytes() < MAX_BYTES * 3, "{} bytes", cache.bytes());
        let multibyte = "\u{1f980}".repeat(MAX_BYTES);
        cache.want(&[want(key(2), &multibyte)]);
        assert!(cache.bytes() < MAX_BYTES * 4, "{} bytes", cache.bytes());
    }

    #[test]
    fn a_cut_is_final_for_the_text_and_reported() {
        let mut cache = HighlightCache::new();
        let job = cache.want(&[want(key(1), "aa\nbb\ncc\n")]).unwrap();
        let mut result = answer(job);
        // The engine stopped after the first line.
        let output = &mut result.done[0].output;
        output.spans.truncate(1);
        output.end = 3;
        output.lines = 1;
        output.tail_end = 3;
        output.cut = Some(Cut::Lines);
        output.resume = None;
        let applied = cache.apply(result);
        assert!(applied.changed);
        assert!(applied.next.is_none(), "a cut text has nothing more to do");
        assert_eq!(cache.state(&key(1), "aa\nbb\ncc\n"), State::Cut(Cut::Lines));
        assert!(cache.want(&[want(key(1), "aa\nbb\ncc\ndd\n")]).is_none());
        let shown = cache.get(&key(1), "aa\nbb\ncc\ndd\n").unwrap();
        assert_eq!(shown.spans(), [(0..1, CodeToken::Keyword)]);
        // A different start begins again.
        assert!(cache.want(&[want(key(1), "zz\nbb\n")]).is_some());
    }

    #[test]
    fn a_text_with_no_roles_is_done_with_no_highlight() {
        let mut cache = HighlightCache::new();
        let job = cache.want(&[want(key(1), "")]);
        assert!(job.is_none(), "an empty text has nothing to tokenize");
        assert_eq!(cache.state(&key(1), ""), State::Done);
        assert!(cache.get(&key(1), "").is_none());
    }

    /// Run every job the cache has for `wants`, as the zone's entity does:
    /// one at a time, each applied before the next.
    fn settle(cache: &mut HighlightCache, grammars: &Grammars, wants: &[Want]) {
        let mut job = cache.want(wants);
        while let Some(next) = job {
            job = cache.apply(next.run(grammars, &Lines::still())).next;
        }
    }

    /// Runs the cache's jobs through the real engine by a clock on which
    /// each line takes `elapsed` and `worked`, until it asks for none: how
    /// many jobs, and how long they took.
    fn run_all(cache: &mut HighlightCache, grammars: &Grammars, elapsed: Duration, worked: Duration) -> (usize, Duration) {
        let (mut jobs, mut took) = (0, Duration::ZERO);
        while let Some(job) = cache.job() {
            let clock = Lines::new(elapsed, worked);
            cache.settle(job.run(grammars, &clock));
            jobs += 1;
            took += elapsed * clock.read.get();
            assert!(jobs < 10_000, "it never ends");
        }
        (jobs, took)
    }

    /// How many of `text`'s lines are coloured under `key`.
    fn lines_coloured(cache: &HighlightCache, key: CodeKey, text: &str) -> usize {
        let light = cache.get(&key, text);
        let last = light.as_ref().and_then(|light| light.spans().last()).map_or(0, |(range, _)| range.end);
        text[..last].lines().count()
    }

    /// The job ends at its slice, between two lines, with what it did, and
    /// goes on from there.
    #[test]
    fn a_job_ends_at_its_slice_with_the_lines_it_did() {
        let text = "let a = 1;\n".repeat(40);
        let mut cache = HighlightCache::new();
        cache.note(&[want(key(1), &text)]);
        let finished = cache.job().unwrap().run(&Grammars::new(), &Lines::new(SLICE / 10, Duration::ZERO));
        let output = &finished.done[0].output;
        assert!(output.stopped, "told to stop between lines by its slice");
        assert_eq!(output.lines, 10);
        assert!(output.resume.is_some() && output.cut.is_none(), "it goes on from there");
        assert!(!cache.settle(finished).is_empty());
        assert_eq!(cache.state(&key(1), &text), State::Pending);
    }

    /// The final review's B1: ordinary code is coloured to its end however
    /// busy the machine is. Each line takes a thousand times the processor
    /// time it costs, so every job ends at its slice, and a zone's jobs add
    /// up to more than a minute; by the time that passed, each block would
    /// have had its two seconds many times over.
    #[test]
    fn a_busy_machine_cuts_no_ordinary_code() {
        let grammars = Grammars::new();
        let text = "let answer = compute(41) + 1; // why\n".repeat(300);
        let mut cache = HighlightCache::new();
        let wants: Vec<Want> = (0..5).map(|n| want(key(n), &text)).collect();
        cache.note(&wants);
        let worked = Duration::from_micros(3) * 37;
        let (jobs, took) = run_all(&mut cache, &grammars, worked * 1_000, worked);
        assert!(jobs > 100 && took > Duration::from_secs(60), "{jobs} jobs, {took:?}");
        for n in 0..5 {
            assert_eq!(cache.state(&key(n), &text), State::Done);
            assert_eq!(lines_coloured(&cache, key(n), &text), 300);
        }
    }

    /// Where a costly text is cut depends on the text alone: at the same
    /// line on an idle machine and on one fifty times slower.
    #[test]
    fn a_costly_text_is_cut_at_the_same_line_whatever_the_load() {
        let grammars = Grammars::new();
        let line = format!("let a = \"{}\";\n", "x".repeat(4_000));
        let text = line.repeat(60);
        // What the slowest lines cost: 50 microseconds a byte.
        let worked = Duration::from_micros(50) * line.len() as u32;
        let cut_at = |load: u32| {
            let mut cache = HighlightCache::new();
            cache.note(&[want(key(1), &text)]);
            run_all(&mut cache, &grammars, worked * load, worked);
            assert_eq!(cache.state(&key(1), &text), State::Cut(Cut::Time));
            lines_coloured(&cache, key(1), &text)
        };
        let idle = cut_at(1);
        // Two seconds over, 170 ms at a time.
        assert!((12..20).contains(&idle), "{idle} lines");
        // A job of a busy machine ends after each line, an idle one's after
        // two: the cut is at the end of the job that passed the limit.
        assert!(cut_at(50).abs_diff(idle) <= 1, "{} and {idle}", cut_at(50));
    }

    /// What a text costs more than an ordinary one: nothing for what real
    /// code was measured at, on a busy machine too, and most of it for the
    /// slowest lines.
    #[test]
    fn ordinary_code_costs_nothing_over_and_a_hostile_line_most_of_its_time() {
        let at = |nanos: u64, read: usize| over(Duration::from_nanos(nanos * read as u64), read);
        for read in [1, 40, 4_096, BUDGET] {
            // Idle, three busy threads a processor, and a machine half as fast as well.
            for nanos in [200, 1_500, 2_700, 5_400] {
                assert_eq!(at(nanos, read), Duration::ZERO, "{nanos} ns a byte, {read} bytes");
            }
        }
        // A few bytes at a time costs what a piece costs, not what its bytes do.
        assert_eq!(over(Duration::from_micros(300), 5), Duration::ZERO);
        for nanos in [45_000, 75_000] {
            let cost = Duration::from_nanos(nanos * 4_096);
            assert!(over(cost, 4_096) > cost * 3 / 4, "{nanos} ns a byte");
        }
    }

    /// A text that arrives in pieces ends up coloured as the whole text is,
    /// whatever the pieces, because the saved state carries over the lines
    /// that are done and the tail is redone.
    #[test]
    fn a_stream_through_the_real_engine_ends_as_the_whole_text_does() {
        let grammars = Grammars::new();
        let source = "fn main() {\n    let s = \"a\n  b\";\n    /* c\n d */\n    let n = 42; // e\n}\n";
        let mut whole = HighlightCache::new();
        settle(&mut whole, &grammars, &[want(key(1), source)]);
        let expected = whole.get(&key(1), source).expect("a highlight").spans().to_vec();
        assert!(expected.len() > 8);
        for piece in [1, 3, 7, 16, 40] {
            let mut cache = HighlightCache::new();
            let mut at = 0;
            while at < source.len() {
                at = (at + piece).min(source.len());
                let text = &source[..at];
                settle(&mut cache, &grammars, &[want(key(1), text)]);
                // What is shown in between is the spans so far over the text so far.
                if let Some(shown) = cache.get(&key(1), text) {
                    assert_eq!(shown.text().as_str(), text);
                }
            }
            assert_eq!(cache.state(&key(1), source), State::Done, "pieces of {piece}");
            assert_eq!(cache.get(&key(1), source).expect("a highlight").spans(), expected, "pieces of {piece}");
        }
    }

    #[test]
    fn a_text_over_the_line_bound_is_cut_through_the_real_engine() {
        let grammars = Grammars::new();
        let text = format!("let a = 1;\n{}\nlet b = 2;\n", "x".repeat(super::super::engine::MAX_LINE + 1));
        let mut cache = HighlightCache::new();
        settle(&mut cache, &grammars, &[want(key(1), &text)]);
        assert_eq!(cache.state(&key(1), &text), State::Cut(Cut::Line));
        let shown = cache.get(&key(1), &text).expect("the first line is coloured");
        assert!(shown.spans().iter().all(|(range, _)| range.end <= 11));
    }

    /// The budget falls inside a character: 2, 3 and 4-byte characters at
    /// every alignment, with and without a smaller item ahead (which moves
    /// `room`), and with no newline at all.
    #[test]
    fn the_budget_may_fall_inside_a_character() {
        for ch in ['\u{e9}', '\u{20ac}', '\u{1f980}'] {
            for shift in 0..4 {
                for ahead in [0usize, 1, 2, 3, 5] {
                    for newline_at in [None, Some(10), Some(BUDGET - 3), Some(BUDGET + 3)] {
                        let mut text = "a".repeat(shift);
                        while text.len() < BUDGET * 2 {
                            text.push(ch);
                        }
                        if let Some(at) = newline_at {
                            // Replace the characters at `at` by a newline, on a boundary.
                            let mut at = at.min(text.len() - 1);
                            while !text.is_char_boundary(at) {
                                at += 1;
                            }
                            let end = text[at..].chars().next().map_or(at, |c| at + c.len_utf8());
                            text.replace_range(at..end, "\n");
                        }
                        let mut cache = HighlightCache::new();
                        let small = "b".repeat(ahead);
                        let wants = [want(key(1), &small), want(key(2), &text)];
                        let mut job = cache.want(if ahead == 0 { &wants[1..] } else { &wants });
                        let mut taken = 0;
                        while let Some(next) = job {
                            for item in &next.items {
                                assert!(item.work.text.is_char_boundary(item.work.text.len()));
                            }
                            taken += next.items.iter().filter(|item| item.key == key(2)).map(|item| item.work.text.len()).sum::<usize>();
                            job = cache.apply(answer(next)).next;
                        }
                        assert_eq!(taken, text.len(), "{ch:?} shift {shift} ahead {ahead} newline {newline_at:?}: every byte goes out once");
                        assert_eq!(cache.state(&key(2), &text), State::Done);
                    }
                }
            }
        }
    }

    /// Anything an agent can write, streamed in pieces that end anywhere,
    /// through the real engine: nothing panics and every span is on
    /// character boundaries and inside the text.
    #[test]
    fn arbitrary_text_streamed_in_odd_pieces_never_panics_and_spans_fit() {
        const ALPHABET: &[&str] = &[
            "a", "Z", "0", " ", "  ", "\t", "\n", "\r\n", "\r", "\0", "{", "}", "(", ")", "[", "]", "<", ">", "\"", "'", "`", "\\", "/", "*", "#", "$", "=", "-",
            "//", "/*", "*/", "fn ", "let ", "if ", "<div>", "\u{e9}", "e\u{301}", "\u{4e2d}", "\u{20ac}", "\u{1f980}", "\u{200d}", "\u{feff}", "\u{202e}", "\u{10ffff}",
        ];
        let grammars = Grammars::new();
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move |bound: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as usize) % bound.max(1)
        };
        let languages: Vec<Language> = Language::all().collect();
        for round in 0..120 {
            let language = languages[round % languages.len()];
            let pieces = if round % 40 == 0 { BUDGET / 2 } else { 20 + next(400) };
            let mut text = String::new();
            for _ in 0..pieces {
                text.push_str(ALPHABET[next(ALPHABET.len())]);
            }
            let mut cache = HighlightCache::new();
            let mut at = 0;
            while at < text.len() {
                at = (at + 1 + next(97)).min(text.len());
                while !text.is_char_boundary(at) {
                    at += 1;
                }
                let shown = &text[..at];
                settle(&mut cache, &grammars, &[want_in(key(1), language, shown)]);
                if let Some(highlight) = cache.get(&key(1), shown) {
                    assert_eq!(highlight.text().as_str(), shown);
                    for (range, _) in highlight.spans() {
                        assert!(shown.is_char_boundary(range.start) && shown.is_char_boundary(range.end) && range.end <= shown.len());
                    }
                    // Every way to slice what the cache gives back is a value, not a panic.
                    let (a, b) = (next(shown.len() + 3), next(shown.len() + 3));
                    let _ = highlight.slice(a.min(b)..a.max(b));
                }
                cache.state(&key(1), shown);
            }
            // The text then changes under the key: a new prefix, and a language that moves.
            let edited = format!("x{text}");
            settle(&mut cache, &grammars, &[want_in(key(1), languages[(round + 7) % languages.len()], &edited)]);
            if let Some(highlight) = cache.get(&key(1), &edited) {
                assert_eq!(highlight.text().as_str(), edited);
            }
        }
    }

    fn want_in<'a>(key: CodeKey, language: Language, text: &'a str) -> Want<'a> {
        Want { key, language, text }
    }

    #[test]
    fn the_keys_of_diff_sides_are_distinct() {
        let side = |hunk, side| CodeKey::Diff { list: List::Main, entry: EntryId(1), item: 0, hunk, side };
        let keys = HashSet::from([side(0, Side::Old), side(0, Side::New), side(1, Side::Old), side(1, Side::New)]);
        assert_eq!(keys.len(), 4);
    }

    #[test]
    fn the_same_entry_of_different_logs_is_different_keys() {
        let key = |list| CodeKey::Message { list, entry: EntryId(4), start: 0 };
        let lists = [List::Main, List::Subagent(ThreadId(1)), List::Subagent(ThreadId(2)), List::Ask(ThreadId(1))];
        let texts: Vec<String> = (1..=lists.len()).map(|lines| "aa\n".repeat(lines)).collect();
        let mut cache = HighlightCache::new();
        let wants: Vec<Want> = lists.iter().zip(&texts).map(|(list, text)| want(key(*list), text)).collect();
        let job = cache.want(&wants).unwrap();
        cache.apply(answer(job));
        assert_eq!(cache.len(), lists.len());
        for (list, text) in lists.iter().zip(&texts) {
            assert_eq!(cache.get(&key(*list), text).unwrap().spans().len(), text.lines().count(), "{list:?}");
        }
    }

    #[test]
    fn noting_starts_no_job_and_the_job_is_made_from_the_text_as_it_is_then() {
        let mut cache = HighlightCache::new();
        assert!(!cache.has_work());
        cache.note(&[want(key(1), "aa\n")]);
        assert!(cache.has_work());
        // The text moves on while the zone waits for its turn: one job, of the newest text.
        cache.note(&[want(key(1), "aa\nbb\n")]);
        let job = cache.job().expect("a job");
        assert_eq!(job.items.len(), 1);
        assert_eq!(job.items[0].work.text, "aa\nbb\n");
        assert!(!cache.has_work(), "a job is out");
        assert!(cache.job().is_none());
        let applied = cache.apply(answer(job));
        assert!(applied.changed && applied.next.is_none());
        assert!(!cache.has_work());
    }

    #[test]
    fn a_shown_key_is_taken_before_one_that_waited_longer() {
        let mut cache = HighlightCache::new();
        cache.note(&[want(key(1), "aa\n"), want(key(2), "bb\n"), want(key(3), "cc\n")]);
        assert!(!cache.shown_waiting());
        cache.show(&HashSet::from([key(3)]));
        assert!(cache.shown_waiting());
        // The budget takes one block's lines at a time: key 3 alone is in the first job
        // when it fills the budget; here all three fit, in the order shown first, then oldest.
        let job = cache.job().unwrap();
        let order: Vec<CodeKey> = job.items.iter().map(|item| item.key).collect();
        assert_eq!(order, [key(3), key(1), key(2)]);
        // What is shown is kept through a key starting again.
        cache.apply(answer(job));
        cache.show(&HashSet::from([key(1)]));
        cache.note(&[want(key(1), "zz\n")]);
        assert!(cache.shown_waiting());
        cache.show(&HashSet::new());
        assert!(!cache.shown_waiting());
    }

    /// A job answered as if it stopped after `lines` lines of its first
    /// item, having cost `over` more than an ordinary text.
    fn answer_stopped(job: Job, lines: usize, over: Duration) -> Finished {
        let mut finished = answer(job);
        let Ran { item, output, worked } = &mut finished.done[0];
        let mut end = 0;
        for _ in 0..lines {
            end += item.work.text[end..].find('\n').map_or(item.work.text.len(), |newline| newline + 1);
        }
        output.spans.retain(|(range, _)| range.end <= item.work.base + end);
        output.tail.clear();
        (output.lines, output.end, output.tail_end) = (item.work.lines_before + lines, item.work.base + end, item.work.base + end);
        output.stopped = true;
        *worked = over + ordinary(end);
        finished
    }

    /// A job answered whole, each of its items having cost `over` more than
    /// an ordinary text.
    fn answer_spending(job: Job, over: Duration) -> Finished {
        let mut finished = answer(job);
        for ran in &mut finished.done {
            ran.worked = over + ordinary(ran.item.work.text.len());
        }
        finished
    }

    /// The security review's point: the total is not escaped by a stream
    /// whose every job finishes the text it has (the key is settled each
    /// time). Once its jobs have added up past [`TOTAL_TIME`], the next piece
    /// starts no job, what is highlighted keeps its colours, and another
    /// block still has its turn.
    #[test]
    fn a_stream_whose_every_job_finishes_is_cut_once_its_time_is_used() {
        let mut cache = HighlightCache::new();
        let mut text = String::new();
        let step = TOTAL_TIME / 4;
        for piece in 0..4 {
            text.push_str("x\n");
            cache.note(&[want(key(1), &text)]);
            let job = cache.job().unwrap_or_else(|| panic!("piece {piece} still has its job"));
            assert!(!cache.settle(answer_spending(job, step)).is_empty());
            assert_eq!(cache.state(&key(1), &text), State::Done, "settled each time, and keeps its colours");
        }
        text.push_str("x\n");
        cache.note(&[want(key(1), &text), want(key(2), "y\n")]);
        assert_eq!(cache.state(&key(1), &text), State::Cut(Cut::Time));
        let job = cache.job().expect("the other block's turn");
        assert_eq!(job.items.len(), 1);
        assert_eq!(job.items[0].key, key(2));
        let shown = text.strip_suffix("x\n").unwrap();
        assert_eq!(cache.get(&key(1), &text).expect("the colours it had").spans().len(), shown.lines().count());
        cache.settle(answer(job));
        assert!(!cache.has_work(), "more text for the used-up key asks for nothing");
        text.push_str("x\n");
        cache.note(&[want(key(1), &text)]);
        assert!(!cache.has_work());
    }

    /// A text that changes so the entry restarts, or an entry that is
    /// evicted and wanted again, does not get a new allowance: what a key
    /// has used is kept for it.
    #[test]
    fn restarting_or_evicting_a_key_does_not_give_it_a_new_allowance() {
        let mut cache = HighlightCache::new();
        cache.note(&[want(key(1), "a\n")]);
        let job = cache.job().unwrap();
        cache.settle(answer_spending(job, TOTAL_TIME));
        cache.note(&[want(key(1), "a\nb\n")]);
        assert_eq!(cache.state(&key(1), "a\nb\n"), State::Cut(Cut::Time));
        // Rewritten from the start: still used up.
        cache.note(&[want(key(1), "other\nb\n")]);
        assert!(!cache.has_work(), "restarted, not refreshed");
        assert_eq!(cache.state(&key(1), "other\nb\n"), State::Cut(Cut::Time));
        // Forgotten (its block paged out) and shown again: the same.
        cache.retain(&HashSet::new());
        assert_eq!(cache.len(), 0);
        cache.note(&[want(key(1), "other\nb\n")]);
        assert!(!cache.has_work());
        // Evicted by a full cache, scrolled back to, and wanted again.
        let mut small = HighlightCache::with_limit(9_000);
        small.note(&[want(key(1), "a\n")]);
        let job = small.job().unwrap();
        small.settle(answer_spending(job, TOTAL_TIME));
        small.show(&HashSet::from([key(2)]));
        small.note(&[want(key(2), &"b\n".repeat(4_000))]);
        assert_eq!(small.state(&key(1), "a\n"), State::Plain, "evicted");
        small.show(&HashSet::from([key(1)]));
        small.note(&[want(key(1), "a\nc\n")]);
        assert_eq!(small.state(&key(1), "a\nc\n"), State::Cut(Cut::Time), "taken in again, and cut");
        assert!(small.job().is_none_or(|job| job.items.iter().all(|item| item.key != key(1))), "no new allowance");
    }

    /// What a job cost counts though its text was rewritten, or forgotten,
    /// while it ran: a text can't be read for nothing by moving on.
    #[test]
    fn a_job_whose_text_moved_on_costs_the_text_all_the_same() {
        let mut cache = HighlightCache::new();
        cache.note(&[want(key(1), "a\n")]);
        let job = cache.job().unwrap();
        cache.note(&[want(key(1), "b\n")]);
        cache.settle(answer_spending(job, TOTAL_TIME));
        assert_eq!(cache.state(&key(1), "b\n"), State::Cut(Cut::Time), "rewritten while it ran");
        assert!(!cache.has_work());
        cache.note(&[want(key(2), "a\n")]);
        let job = cache.job().unwrap();
        cache.retain(&HashSet::new());
        cache.settle(answer_spending(job, TOTAL_TIME));
        cache.note(&[want(key(2), "b\n")]);
        assert_eq!(cache.state(&key(2), "b\n"), State::Cut(Cut::Time), "forgotten while it ran");
    }

    /// The ledger holds a number of keys, and a full one forgets the blocks
    /// that cost least: a cut block isn't pushed out of it by any number of
    /// cheaper ones.
    #[test]
    fn a_full_ledger_forgets_what_cost_least() {
        let mut cache = HighlightCache::new();
        let mut spend = |n: u64, over: Duration| {
            cache.note(&[want(key(n), "a\n")]);
            let job = cache.job().unwrap();
            cache.settle(answer_spending(job, over));
            cache.retain(&HashSet::new());
            assert!(cache.ledger.len() <= LEDGER_KEYS + LEDGER_SLACK);
            cache.ledger.contains_key(&key(0))
        };
        spend(0, TOTAL_TIME);
        let others = 2 * LEDGER_KEYS as u64;
        assert!((1..others).all(|n| spend(n, TOTAL_TIME / 2)), "the cut block is remembered");
        // Only as many blocks that cost as much push it out.
        let pushed = (others..2 * others).position(|n| !spend(n, TOTAL_TIME * 2)).expect("a full one forgets it");
        assert!(pushed >= LEDGER_KEYS - 1, "after {pushed} others");
    }

    /// Another session's entries have the old ones' numbers: nothing is held
    /// against them, and a job still out for the old log is dropped.
    #[test]
    fn starting_over_forgets_every_key_and_drops_the_job_that_is_out() {
        let mut cache = HighlightCache::new();
        cache.note(&[want(key(1), "a\n")]);
        let job = cache.job().unwrap();
        cache.settle(answer_spending(job, TOTAL_TIME));
        cache.note(&[want(key(1), "a\nb\n"), want(key(2), "c\n")]);
        let old = cache.job().unwrap();
        cache.start_over();
        assert!(old.stopped());
        assert!(cache.is_empty());
        cache.note(&[want(key(1), "a\nb\n")]);
        let job = cache.job().expect("another block, with its own two seconds");
        assert!(cache.settle(answer(old)).is_empty(), "the old log's result is none of its");
        assert!(!cache.settle(answer(job)).is_empty());
        assert_eq!(cache.state(&key(1), "a\nb\n"), State::Done);
    }

    /// Review S2: of shown code that doesn't fit, what is coloured stays so,
    /// and the rest is read once at most and left plain, however often it is
    /// noted again.
    #[test]
    fn shown_keys_do_not_push_each_other_out() {
        let texts: Vec<String> = (0..12).map(|n| format!("{n}\n").repeat(1_000)).collect();
        let notes: Vec<Want> = texts.iter().enumerate().map(|(n, text)| want(key(n as u64), text)).collect();
        let mut cache = HighlightCache::with_limit(200_000);
        cache.show(&notes.iter().map(|want| want.key).collect());
        let mut items = 0;
        let mut coloured = Vec::new();
        for round in 0..20 {
            cache.note(&notes);
            while let Some(job) = cache.job() {
                items += job.items.len();
                cache.settle(answer(job));
                assert!(items <= 2 * notes.len(), "read again and again");
            }
            let now: Vec<usize> = (0..notes.len()).filter(|n| cache.get(&notes[*n].key, notes[*n].text).is_some()).collect();
            assert!(coloured.iter().all(|n| now.contains(n)), "round {round}: {coloured:?} became {now:?}");
            coloured = now;
        }
        assert!(coloured.len() >= 2 && coloured.len() < notes.len(), "{coloured:?}");
        // What leaves the view makes room for what stayed plain.
        let last = notes[notes.len() - 1];
        cache.show(&HashSet::from([last.key]));
        cache.note(&[last]);
        let job = cache.job().expect("it is taken in now");
        cache.settle(answer(job));
        assert!(cache.get(&last.key, last.text).is_some());
    }

    /// Review B1: a job that is out is told to stop (it ends between two
    /// lines) when the text it reads moved on, when the key is forgotten, or
    /// when the zone closes; growth of the text it reads is no reason.
    #[test]
    fn a_job_is_told_to_stop_when_what_it_reads_is_no_longer_wanted() {
        let mut cache = HighlightCache::new();
        cache.note(&[want(key(1), "a\nb\n")]);
        let job = cache.job().unwrap();
        cache.note(&[want(key(1), "a\nb\nc\n")]);
        assert!(!job.stopped(), "a text that grew is read on");
        cache.note(&[want(key(1), "z\nb\n")]);
        assert!(job.stopped(), "its prefix changed");

        let mut cache = HighlightCache::new();
        cache.note(&[want(key(1), "a\n"), want(key(2), "b\n")]);
        let job = cache.job().unwrap();
        cache.retain(&HashSet::from([key(2)]));
        assert!(job.stopped(), "a key it reads is forgotten");

        let mut cache = HighlightCache::new();
        cache.note(&[want(key(1), "a\n"), want(key(2), "b\n")]);
        let job = cache.job().unwrap();
        cache.retain(&HashSet::from([key(1), key(2), key(3)]));
        assert!(!job.stopped(), "nothing it reads is gone");
        cache.stop_job();
        assert!(job.stopped(), "the zone closes");
    }

    /// Review B1: a job that ended on its time slice has done what it did,
    /// and its key waits behind the others for the rest.
    #[test]
    fn a_job_stopped_by_its_slice_keeps_its_lines_and_its_key_goes_to_the_back() {
        let big = "x\n".repeat(BUDGET);
        let mut cache = HighlightCache::new();
        cache.note(&[want(key(1), &big)]);
        cache.note(&[want(key(2), "y\n")]);
        let job = cache.job().unwrap();
        assert_eq!(job.items.len(), 1, "the big one fills the job");
        assert!(!cache.settle(answer_stopped(job, 10, Duration::from_millis(250))).is_empty());
        assert_eq!(cache.state(&key(1), &big), State::Pending);
        let next = cache.job().unwrap();
        assert_eq!(next.items[0].key, key(2), "the one that waited goes first now");
        assert_eq!(next.items[1].key, key(1));
        assert_eq!(next.items[1].work.base, 20, "from where it stopped");
    }

    /// Review B1, the user's point: a block that has used its time is cut for
    /// good, keeps its colours, and is not tried again on a redraw or a new
    /// piece.
    #[test]
    fn a_text_that_has_used_its_time_is_cut_and_never_tried_again() {
        let mut cache = HighlightCache::new();
        let text = "x\n".repeat(100);
        cache.note(&[want(key(1), &text)]);
        let job = cache.job().unwrap();
        assert!(!cache.settle(answer_stopped(job, 10, TOTAL_TIME)).is_empty());
        assert_eq!(cache.state(&key(1), &text), State::Cut(Cut::Time));
        assert!(!cache.has_work(), "nothing more is asked for it");
        let more = format!("{text}more\n");
        cache.note(&[want(key(1), &more)]);
        assert!(!cache.has_work(), "a new piece does not start it again");
        assert!(cache.job().is_none());
        let light = cache.get(&key(1), &more).expect("what it had stays coloured");
        assert_eq!(light.spans().len(), 10);
        // A text of the same key that begins differently is another text, and
        // not a new allowance.
        cache.note(&[want(key(1), "other\n")]);
        assert!(!cache.has_work());
        // The sum of what its jobs spent cuts it, not one job's.
        let mut cache = HighlightCache::new();
        cache.note(&[want(key(1), &text)]);
        let slice = TOTAL_TIME / 4;
        for round in 1..=4 {
            let job = cache.job().expect("still wanted");
            cache.settle(answer_stopped(job, 5, slice));
            let cut = matches!(cache.state(&key(1), &text), State::Cut(Cut::Time));
            assert_eq!(cut, round == 4, "round {round}");
        }
    }

    #[test]
    fn settling_takes_the_result_and_starts_nothing_so_the_next_job_is_made_at_its_turn() {
        let big = "x\n".repeat(BUDGET / 2 + 100);
        let mut cache = HighlightCache::new();
        cache.note(&[want(key(1), &big)]);
        let first = cache.job().unwrap();
        // The text moves on while the first job runs.
        let longer = format!("{big}y\n");
        cache.note(&[want(key(1), &longer)]);
        assert!(!cache.has_work(), "a job is out");
        assert!(!cache.settle(answer(first)).is_empty());
        assert!(cache.has_work(), "no job was started for what is left");
        let second = cache.job().unwrap();
        assert!(second.items[0].work.base > 0);
        assert!(second.items[0].work.text.len() <= BUDGET + 2, "from the text as it is now");
        assert!(cache.settle(Finished { job: 99, done: Vec::new() }).is_empty(), "a result of no job out changes nothing");
    }

    #[test]
    fn a_job_taken_when_the_budget_is_full_leaves_the_rest_for_the_next_turn() {
        let big = "x\n".repeat(BUDGET / 2 + 100);
        let mut cache = HighlightCache::new();
        cache.note(&[want(key(1), &big), want(key(2), "aa\n")]);
        cache.show(&HashSet::from([key(2)]));
        let first = cache.job().unwrap();
        assert_eq!(first.items[0].key, key(2), "the shown key goes first");
        assert!(first.items.len() == 2 && first.bytes() <= BUDGET + 2);
        let applied = cache.apply(answer(first));
        let second = applied.next.expect("the rest of the big text is another job");
        assert_eq!(second.items.len(), 1);
        assert!(second.items[0].work.base > 0);
    }
}
