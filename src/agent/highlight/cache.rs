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
//!   states, the least recently drawn key out first.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use brindle_ui::{CodeHighlight, CodeSpan};

use super::engine::{self, Cut, Grammars, MAX_BYTES, Output, Resume, TOTAL_TIME, Work};
use super::language::Language;
use crate::agent::transcript::{AttachmentId, EntryId};

/// A job takes at most this many bytes of source (a whole line over it is
/// still taken, if it comes first): what the background thread does in one
/// go, so a fast stream coalesces into a few jobs.
pub const BUDGET: usize = 64 * 1024;

/// A zone's cache holds at most this many bytes of text, spans and states:
/// counted when keys are noted and results applied, so a draw's copy of a
/// highlight (`get` builds one, counted at the next note) can take it to
/// about twice this, 16 MiB, until then.
pub const CACHE_BYTES: usize = 8 * 1024 * 1024;

/// What a saved parse state counts for, besides half its weight (the debug
/// text the weight measures is about twice the state's bytes).
const RESUME_BASE: usize = 1024;

/// A zone's cache holds at most this many keys: a message of thousands of
/// one-line fences is held to the ones that fit, the shown first.
pub const MAX_KEYS: usize = 2_000;

/// A zone whose jobs have run their whole slice this many times asks for no
/// more jobs (real code runs a job in a few milliseconds).
pub const MAX_SLOW_JOBS: u32 = 16;

/// All the jobs of a zone together may run this long: real code costs
/// milliseconds a block (a day's conversation, a few seconds), so only
/// hostile text, streamed in pieces that are each under every other limit,
/// reaches it.
pub const ZONE_TIME: Duration = Duration::from_secs(60);

/// How many keys the cache remembers the time of after forgetting them.
const LEDGER_KEYS: usize = 4_096;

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

/// Which of a zone's two conversations an entry belongs to: an entry's
/// number means its own in each (the main conversation's and the shown
/// subagent's), so a key names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum List {
    Main,
    Subagent,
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
    /// until its time slice is over or it is told to stop, between lines
    /// ([`engine::pace`]); what it did not get to is the next job's.
    pub fn run(self, grammars: &Grammars) -> Finished {
        let mut go_on = engine::pace(self.stop.clone());
        self.run_while(grammars, &mut go_on)
    }

    /// [`Job::run`] with the question of whether to go on given.
    pub fn run_while(self, grammars: &Grammars, go_on: &mut dyn FnMut() -> bool) -> Finished {
        let done = self
            .items
            .into_iter()
            .map(|item| {
                let output = engine::tokenize_while(grammars, &item.work, go_on);
                (item, output)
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

/// A [`Job`]'s results, for [`HighlightCache::apply`].
#[derive(Debug)]
pub struct Finished {
    job: u64,
    done: Vec<(Item, Output)>,
}

/// What applying a [`Finished`] did.
#[derive(Debug)]
pub struct Applied {
    /// Whether anything drawn changed: a span, a tail, or a key's state.
    pub changed: bool,
    /// The job to run next, if more is wanted.
    pub next: Option<Job>,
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
    /// How long jobs have run for it: [`TOTAL_TIME`] of it cuts the text.
    spent: Duration,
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
            spent: Duration::ZERO,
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
        // The highlight built for a draw holds the shown text and its spans again.
        let built = self.built.borrow().as_ref().map_or(0, |built| built.text().len() + std::mem::size_of_val(built.spans()));
        ENTRY_BASE + self.wanted.len() + self.covered.len() + spans + state + built
    }

    /// Forget what was tokenized: the text no longer starts with it.
    /// The time it has used stays: a text rewritten from the start is not a
    /// new allowance.
    fn restart(&mut self, generation: u64, language: Language, waiting_since: u64) {
        let used = self.used.get();
        let (wanted, shown, spent) = (std::mem::take(&mut self.wanted), self.shown, self.spent);
        *self = Self::new(generation, language, used);
        self.wanted = wanted;
        self.shown = shown;
        self.spent = spent;
        self.waiting_since = waiting_since;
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
    /// What keys that were forgotten had used, so a block that is paged out
    /// and shown again, or evicted and wanted again, is not a new allowance.
    ledger: HashMap<CodeKey, Duration>,
    /// The keys shown, as [`HighlightCache::show`] last said.
    shown_keys: HashSet<CodeKey>,
    /// How many jobs ran their whole slice.
    slow: u32,
    /// How long all its jobs ran for.
    used: Duration,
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
        Self { entries: HashMap::new(), clock: Cell::new(0), in_flight: None, stop: None, ledger: HashMap::new(), shown_keys: HashSet::new(), slow: 0, used: Duration::ZERO, jobs: 0, limit }
    }

    /// Whether the zone has had all the job time it is given: it asks for no
    /// more, and what is not highlighted yet stays plain.
    fn exhausted(&self) -> bool {
        self.slow >= MAX_SLOW_JOBS || self.used >= ZONE_TIME
    }

    /// Remember what a key that is going used.
    fn remember(&mut self, key: CodeKey, spent: Duration) {
        if spent.is_zero() {
            return;
        }
        self.ledger.insert(key, spent);
        if self.ledger.len() > LEDGER_KEYS {
            // The ones that used up their time are the ones worth keeping.
            self.ledger.retain(|_, spent| *spent >= TOTAL_TIME);
            if self.ledger.len() > LEDGER_KEYS {
                self.ledger.clear();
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
        let mut total = self.bytes();
        for want in wants {
            let now = self.tick();
            let text = clip(want.text);
            let is_shown = self.shown_keys.contains(&want.key);
            // A key the cache has no room for, and that nobody looks at, is
            // not taken in (it would be taken out again, or take out what is
            // drawn): it is drawn plain until it is shown.
            if !self.entries.contains_key(&want.key) {
                let room = total + text.len() <= self.limit && self.entries.len() < MAX_KEYS;
                if !is_shown && !room {
                    continue;
                }
                total += text.len();
            }
            // What the key used before it was forgotten is still counted.
            let remembered = self.ledger.get(&want.key).copied().unwrap_or_default();
            let giving_up = self.exhausted();
            let entry = self.entries.entry(want.key).or_insert_with(|| {
                let mut entry = Entry::new(now, want.language, now);
                entry.spent = remembered;
                entry.shown = is_shown;
                entry
            });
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
            // A text that has used its time, or a zone whose jobs keep
            // hitting their slice, gets no job for more text, whether it
            // arrives as a piece, a rewrite or a key forgotten and wanted
            // again: what it has stays coloured and the rest is plain.
            if !entry.settled() && !entry.running && (entry.spent >= TOTAL_TIME || giving_up) {
                entry.cut_for_time();
            }
            if moved_on {
                self.stop_job();
            }
        }
        self.evict();
    }

    /// Whether a job could be made now: no job is out, and some key has text
    /// to tokenize.
    pub fn has_work(&self) -> bool {
        self.in_flight.is_none() && !self.exhausted() && self.entries.values().any(|entry| !entry.settled() && !entry.running)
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

    /// Take a job's results: each key's spans, tail and state, unless the
    /// key is gone or began again meanwhile, or its text is no longer the
    /// one the job read (then it begins again). Returns what changed and the
    /// next job.
    pub fn apply(&mut self, finished: Finished) -> Applied {
        // A result of a job that was abandoned is not the job that is out.
        if self.in_flight != Some(finished.job) {
            return Applied { changed: false, next: None };
        }
        self.in_flight = None;
        self.stop = None;
        let mut changed = false;
        // A job that ran its whole slice is a slow one. Real code is a few
        // milliseconds a job; a zone that has had [`MAX_SLOW_JOBS`] of them
        // (many small hostile fences, each under its own total) asks for
        // no more, so it cannot hold the app's one job for long.
        let job_spent: Duration = finished.done.iter().map(|(_, output)| output.spent).sum();
        if job_spent >= engine::SLICE {
            self.slow += 1;
        }
        // And the whole of what its jobs ever ran for is bounded too, for
        // hostile fences streamed so that no one job is slow.
        self.used += job_spent;
        for (item, output) in finished.done {
            let Some(entry) = self.entries.get_mut(&item.key) else { continue };
            if entry.generation != item.generation {
                continue;
            }
            entry.running = false;
            let (base, end) = (item.work.base, output.tail_end);
            let consumed = end.saturating_sub(base);
            // The job read the text as it was; it counts only if the text still has those bytes there.
            let same = base == entry.done_to
                && end <= entry.wanted.len()
                && item.work.text.get(..consumed).is_some_and(|read| entry.wanted.get(base..end) == Some(read));
            if !same {
                let now = self.clock.get() + 1;
                self.clock.set(now);
                let language = entry.language;
                entry.restart(now, language, now);
                continue;
            }
            let before = (entry.settled(), entry.cut);
            let (stopped, spent) = (output.stopped, output.spent);
            changed |= !output.spans.is_empty() || output.tail != entry.tail;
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
            // The time it has used. A text that has used its total is not
            // tried again, on a redraw or a new piece: what it has stays
            // coloured and the rest is plain.
            entry.spent += spent;
            if entry.cut.is_none() && entry.spent >= TOTAL_TIME && !entry.settled() {
                entry.cut_for_time();
            }
            // A job that was told to stop leaves the rest of the text to the
            // next one, behind the others that wait.
            if stopped {
                entry.waiting_since = self.clock.get() + 1;
                self.clock.set(entry.waiting_since);
            }
            changed |= before != (entry.settled(), entry.cut);
            if !changed {
                continue;
            }
            // What was built for a draw is over the old cover.
            *entry.built.borrow_mut() = None;
        }
        if self.exhausted() {
            for entry in self.entries.values_mut().filter(|entry| !entry.settled() && !entry.running) {
                entry.cut_for_time();
                changed = true;
            }
        }
        self.evict();
        Applied { changed, next: self.next_job() }
    }

    /// [`HighlightCache::apply`] for a shell that makes its next job at its
    /// turn: what the cache would start next is not started (so it is made
    /// from the text as it is then). Whether anything drawn changed.
    pub fn settle(&mut self, finished: Finished) -> bool {
        let applied = self.apply(finished);
        if applied.next.is_some() {
            self.abandon();
        }
        applied.changed
    }

    /// Forget a job that will never come back (its task was dropped), so the
    /// next [`HighlightCache::want`] can start another.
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
        let gone: Vec<(CodeKey, Duration)> =
            self.entries.iter().filter(|(key, _)| !keep.contains(key)).map(|(key, entry)| (*key, entry.spent)).collect();
        self.entries.retain(|key, _| keep.contains(key));
        for (key, spent) in gone {
            self.remember(key, spent);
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

    /// Drop the least recently used keys until it fits.
    /// Drop keys until it fits its bytes and its number of keys: the ones
    /// not shown first, and among them the longest since drawn. One pass:
    /// the order is made once, not looked for again for each key dropped.
    fn evict(&mut self) {
        let mut total = self.bytes();
        if total <= self.limit && self.entries.len() <= MAX_KEYS {
            return;
        }
        let mut order: Vec<(bool, u64, CodeKey)> = self.entries.iter().map(|(key, entry)| (entry.shown, entry.used.get(), *key)).collect();
        order.sort_unstable_by_key(|(shown, used, _)| (*shown, *used));
        for (_, _, key) in order {
            if (total <= self.limit && self.entries.len() <= MAX_KEYS) || self.entries.len() <= 1 {
                break;
            }
            if let Some(gone) = self.entries.remove(&key) {
                total = total.saturating_sub(gone.cost());
                if gone.running {
                    self.stop_job();
                }
                self.remember(key, gone.spent);
            }
        }
    }

    /// The job for what is waiting, if no job is out: the keys with work, the
    /// one waiting longest first, each from where its done lines end, up to
    /// [`BUDGET`] bytes.
    fn next_job(&mut self) -> Option<Job> {
        if self.in_flight.is_some() || self.exhausted() {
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
                (item, output)
            })
            .collect();
        Finished { job: id, done }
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
        assert!(cache.settle(answer(job)));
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
        let mut cache = HighlightCache::with_limit(10_000);
        for n in 1..=3 {
            let job = cache.want(&[want(key(n), &text)]);
            if let Some(job) = job {
                cache.apply(answer(job));
            }
        }
        // Two keys of this size fit in 10 KB; `1` is the oldest and went.
        for n in 1..=3 {
            if let Some(job) = cache.want(&[want(key(n), &text)]) {
                cache.apply(answer(job));
            }
        }
        assert!(cache.bytes() <= 10_000 + 3_000, "{} bytes", cache.bytes());
        assert!(cache.len() < 3);
        // Drawing a key keeps it: the oldest by want, drawn last, outlives the newer.
        let mut cache = HighlightCache::with_limit(20_000);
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
        let (item, output) = &mut result.done[0];
        let _ = item;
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
            job = cache.apply(next.run(grammars)).next;
        }
    }

    /// A text that arrives in pieces ends up coloured as the whole text is,
    /// whatever the pieces, because the saved state carries over the lines
    /// that are done and the tail is redone.
    /// Review B1 through the real engine: a job of hostile Python (each line
    /// costs about 0.15 s) ends on its time slice with some of its lines,
    /// where it ran for a minute before, and what it did is kept. A line
    /// costs more than a few milliseconds on any machine that runs this, so
    /// 40 of them cannot all be done in a slice of 250 ms.
    #[test]
    fn a_hostile_job_ends_at_its_slice_with_the_lines_it_did() {
        let grammars = Grammars::new();
        let line = format!("x = \"{}\n", "${".repeat(2_000));
        let text = line.repeat(40);
        let mut cache = HighlightCache::new();
        let want = Want { key: key(1), language: Language::Python, text: &text };
        cache.note(&[want]);
        let finished = cache.job().unwrap().run(&grammars);
        let (_, output) = &finished.done[0];
        assert!(output.stopped, "told to stop between lines by its slice");
        assert!(output.lines > 0 && output.lines < 40, "{} lines", output.lines);
        assert!(output.resume.is_some() && output.cut.is_none(), "it goes on from there");
        assert!(cache.settle(finished));
        assert_eq!(cache.state(&key(1), &text), State::Pending);
    }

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
    fn the_same_entry_of_the_two_conversations_is_two_keys() {
        let key = |list| CodeKey::Message { list, entry: EntryId(4), start: 0 };
        let mut cache = HighlightCache::new();
        let job = cache.want(&[want(key(List::Main), "aa\n"), want(key(List::Subagent), "zz\nyy\n")]).unwrap();
        cache.apply(answer(job));
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.get(&key(List::Main), "aa\n").unwrap().spans().len(), 1);
        assert_eq!(cache.get(&key(List::Subagent), "zz\nyy\n").unwrap().spans().len(), 2);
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
    /// item, having run for `spent`.
    fn answer_stopped(job: Job, lines: usize, spent: Duration) -> Finished {
        let mut finished = answer(job);
        let (item, output) = &mut finished.done[0];
        let mut end = 0;
        for _ in 0..lines {
            end += item.work.text[end..].find('\n').map_or(item.work.text.len(), |newline| newline + 1);
        }
        output.spans.retain(|(range, _)| range.end <= item.work.base + end);
        output.tail.clear();
        (output.lines, output.end, output.tail_end) = (item.work.lines_before + lines, item.work.base + end, item.work.base + end);
        (output.stopped, output.spent) = (true, spent);
        finished
    }

    /// A job answered whole, each of its items having run for `spent`.
    fn answer_spending(job: Job, spent: Duration) -> Finished {
        let mut finished = answer(job);
        for (_, output) in &mut finished.done {
            output.spent = spent;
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
        let step = engine::TOTAL_TIME / 4;
        for piece in 0..4 {
            text.push_str("x\n");
            cache.note(&[want(key(1), &text)]);
            let job = cache.job().unwrap_or_else(|| panic!("piece {piece} still has its job"));
            assert!(cache.settle(answer_spending(job, step)));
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
        cache.settle(answer_spending(job, engine::TOTAL_TIME));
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
        // Evicted by a full cache and wanted again.
        let mut small = HighlightCache::with_limit(4 * 1024);
        small.show(&HashSet::from([key(2)]));
        small.note(&[want(key(1), "a\n")]);
        let job = small.job().unwrap();
        small.settle(answer_spending(job, engine::TOTAL_TIME));
        small.note(&[want(key(2), &"b\n".repeat(4_000))]);
        assert_eq!(small.state(&key(1), "a\n"), State::Plain, "evicted");
        small.note(&[want(key(1), "a\nc\n")]);
        assert!(small.job().is_none_or(|job| job.items.iter().all(|item| item.key != key(1))), "no new allowance");
    }

    /// Many small fences each under the limit cannot hold the app's job
    /// slot for long: after a zone's jobs have hit their slice 16 times
    /// it asks for no more.
    #[test]
    fn a_zone_whose_jobs_keep_hitting_their_slice_asks_for_no_more() {
        let mut cache = HighlightCache::new();
        // Each text fills a job.
        let full = ("x".repeat(8_191) + "\n").repeat(8);
        for n in 0..40 {
            cache.note(&[want(key(n), &full)]);
        }
        let mut taken = 0;
        while let Some(job) = cache.job() {
            taken += 1;
            assert!(taken <= 16, "no job past the 16th");
            cache.settle(answer_spending(job, engine::SLICE));
        }
        assert_eq!(taken, 16);
        assert!(!cache.has_work());
        cache.note(&[want(key(99), "z\n")]);
        assert!(!cache.has_work() && cache.job().is_none(), "nothing more is asked for, whatever the key");
        assert_eq!(cache.state(&key(99), "z\n"), State::Cut(Cut::Time));
    }

    /// Hostile fences streamed so that no job is slow and none is a key's
    /// total (each key a fraction of its allowance, each job under a
    /// slice) are bounded by the zone's whole time.
    #[test]
    fn a_zone_whose_jobs_add_up_to_its_whole_time_asks_for_no_more() {
        let mut cache = HighlightCache::new();
        let each = engine::SLICE / 2;
        let mut taken = 0u32;
        let mut last = 0;
        for n in 0..10_000 {
            last = n;
            cache.note(&[want(key(n), "x\n")]);
            let Some(job) = cache.job() else { break };
            taken += 1;
            cache.settle(answer_spending(job, each));
        }
        assert_eq!(u64::from(taken), ZONE_TIME.as_millis() as u64 / each.as_millis() as u64);
        assert_eq!(cache.state(&key(last), "x\n"), State::Cut(Cut::Time));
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
        assert!(cache.settle(answer_stopped(job, 10, Duration::from_millis(250))));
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
        assert!(cache.settle(answer_stopped(job, 10, engine::TOTAL_TIME)));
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
        let slice = engine::TOTAL_TIME / 4;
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
        assert!(cache.settle(answer(first)));
        assert!(cache.has_work(), "no job was started for what is left");
        let second = cache.job().unwrap();
        assert!(second.items[0].work.base > 0);
        assert!(second.items[0].work.text.len() <= BUDGET + 2, "from the text as it is now");
        assert!(!cache.settle(Finished { job: 99, done: Vec::new() }), "a result of no job out changes nothing");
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
