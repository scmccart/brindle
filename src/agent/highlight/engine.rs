//! The tokenizer: a code text in, spans of the seven colour roles out
//! (`agents-code-highlighting`, design decisions 1, 3, 4 and 5).
//!
//! The only file that names `syntect` and `two_face` (`tests/architecture.rs`
//! checks it), so the engine's name and API change in one place. TextMate
//! grammars run on `syntect`, with the regular expressions of Oniguruma, a C
//! library, and the set is bat's, from `two-face`. Brindle uses only
//! parsing: the scopes a grammar gives a token become one of the seven roles
//! in `scopes.rs`, and no theme data is built in.
//!
//! [`tokenize`] is pure given the grammars: the same [`Work`] gives the same
//! [`Output`], and it runs on the background executor, never on the UI
//! thread (`process R13`). The code is another process's text, so:
//!
//! - every cost has a ceiling ([`MAX_LINES`], [`MAX_BYTES`], [`MAX_LINE`],
//!   [`MAX_STATE`]); past one the rest is plain, said by the [`Cut`]
//!   (`railway R5`);
//! - a parse error ends highlighting as a cut, a value and never a panic
//!   (`railway R1`), and a panic from a grammar's pattern is caught at the
//!   door and ends it the same way;
//! - the one thing a line's time depends on is Oniguruma, which cannot be
//!   interrupted from outside: a search stops by itself at its retry limits
//!   ([`RETRY_PER_MATCH`] a start position and [`RETRY_PER_SEARCH`] a
//!   search, set before the first match), and the line's length bound keeps
//!   the number of start positions small. Between lines a job asks whether
//!   to go on ([`tokenize_while`]): it ends with what it has when its time
//!   slice is over ([`SLICE`]) or its zone told it to stop, and a text that
//!   has used [`TOTAL_TIME`] of jobs is cut for good ([`Cut::Time`]).
//!   `tests` measures the slowest grammars on the worst input each has.

use std::collections::HashMap;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once, OnceLock};
use std::time::{Duration, Instant};

use brindle_ui::{CodeSpan, CodeToken};
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

use super::language::Language;
use super::scopes::role_for;

/// A block is highlighted up to its 2,000th line.
pub const MAX_LINES: usize = 2_000;

/// A block is highlighted up to its 256 KiB.
pub const MAX_BYTES: usize = 256 * 1024;

/// A line over 4,096 bytes (minified code, a data blob) ends highlighting at
/// that line: a regular expression engine's cost grows with the line, and
/// skipping one line would leave the state wrong for the rest.
pub const MAX_LINE: usize = 4_096;

/// Highlighting ends when the parser's saved state is larger than this (the
/// length of its debug text, about twice its bytes): the contexts a grammar
/// has open pile up without bound on text such as a line of `<div>`s, and the
/// state of such a text would outgrow the cache's. Real code's is a few
/// kilobytes (a hundred nested scopes, which the grammars stop at, is about
/// 14 KB).
pub const MAX_STATE: usize = 128 * 1024;

/// A highlight has at most this many spans (a text of `<a<a<a` makes one a
/// byte): a redraw builds a text run for each and every `notify` redraws the
/// window, so a hostile text must not make that cost grow with its size.
pub const MAX_SPANS: usize = 20_000;

/// A job ends after this long, between two lines, with what it has: the
/// others waiting for the app's one job get their turn.
pub const SLICE: Duration = Duration::from_millis(250);

/// A text that has used this much of jobs is not highlighted any more: a
/// hostile one costs this at most, once, however it is streamed.
pub const TOTAL_TIME: Duration = Duration::from_secs(2);

/// Why a text is not highlighted to its end. A cut is final for that text:
/// what comes after is drawn plain (and what comes before keeps its colours).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    /// The text has used [`TOTAL_TIME`] of jobs.
    Time,
    /// The highlight has more than [`MAX_SPANS`] spans.
    Spans,
    /// The text has more than [`MAX_LINES`] lines.
    Lines,
    /// The text is longer than [`MAX_BYTES`].
    Bytes,
    /// A line is longer than [`MAX_LINE`].
    Line,
    /// The parser's state grew past [`MAX_STATE`]. Measured when a job
    /// ends (measuring costs about the state's size), so where a block is cut
    /// depends on how its text was cut into jobs.
    Nesting,
    /// The engine failed on a line: a parse error or a panic in a pattern.
    Failed,
    /// The grammars have no syntax for the language (never, with the set
    /// this builds on: a test finds every language's).
    NoGrammar,
}

impl Cut {
    /// The dump's word for it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Time => "time",
            Self::Spans => "spans",
            Self::Lines => "lines",
            Self::Bytes => "bytes",
            Self::Line => "line",
            Self::Nesting => "nesting",
            Self::Failed => "failed",
            Self::NoGrammar => "no-grammar",
        }
    }
}

/// The grammars, decoded on first use. Cheap to clone: the clones share the
/// one set, which the first [`Grammars::set`] decodes (a few milliseconds of
/// work is never on the UI thread, because only a job calls it).
#[derive(Clone, Default)]
pub struct Grammars {
    set: Arc<OnceLock<SyntaxSet>>,
    /// How many times this set was decoded: once, however many jobs raced.
    #[cfg(test)]
    decoded: Arc<std::sync::atomic::AtomicUsize>,
}

impl Grammars {
    pub fn new() -> Self {
        Self::default()
    }

    /// The syntaxes, `two-face`'s bat set with a newline ending each line.
    fn set(&self) -> &SyntaxSet {
        self.set.get_or_init(|| {
            // Before the first match anywhere: the limits are the library's globals.
            LIMITS.call_once(|| set_retry_limits(RETRY_PER_MATCH, RETRY_PER_SEARCH));
            let started = Instant::now();
            #[cfg(test)]
            self.decoded.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let set = two_face::syntax::extra_newlines();
            log::debug!("highlight: decoded {} syntaxes in {:?}", set.syntaxes().len(), started.elapsed());
            set
        })
    }

    /// Whether the set is decoded: the first job pays for it.
    #[cfg(test)]
    pub fn is_ready(&self) -> bool {
        self.set.get().is_some()
    }

    /// The syntax a language is highlighted with.
    fn syntax(&self, language: Language) -> Option<&SyntaxReference> {
        self.set().find_syntax_by_name(syntax_name(language))
    }
}

static LIMITS: Once = Once::new();

/// Oniguruma's limit on one start position's backtracking.
const RETRY_PER_MATCH: u64 = 20_000;

/// Oniguruma's limit on one search's backtracking, over all its start
/// positions.
const RETRY_PER_SEARCH: u64 = 20_000;

/// Set Oniguruma's two limits on a match's work (process-wide), in retries
/// of its backtracking: one start position's, and one search's whole.
/// Oniguruma's own defaults are 10 million and none, which let one line of
/// 4,096 spaces take seconds in the slowest grammars (`tests`).
fn set_retry_limits(per_match: u64, per_search: u64) {
    // SAFETY: both only store a number in a global of the C library, which a
    // match copies when it starts; they are set before the first match
    // (`Grammars::set`), once.
    unsafe {
        onig_sys::onig_set_retry_limit_in_match(per_match as _);
        onig_sys::onig_set_retry_limit_in_search(per_search as _);
    }
}

/// The name of each language's syntax in the set. `jsx` and `javascript` use
/// the Babel grammar (design decision 9); `hcl` bat's Terraform.
fn syntax_name(language: Language) -> &'static str {
    match language {
        Language::Bash => "Bourne Again Shell (bash)",
        Language::Css => "CSS",
        Language::Diff => "Diff",
        Language::Html => "HTML",
        Language::JavaScript => "JavaScript (Babel)",
        Language::Json => "JSON",
        Language::Jsx => "JavaScript (Babel)",
        Language::Markdown => "Markdown",
        Language::Python => "Python",
        Language::Sql => "SQL",
        Language::Tsx => "TypeScriptReact",
        Language::TypeScript => "TypeScript",
        Language::Yaml => "YAML",
        Language::C => "C",
        Language::Cpp => "C++",
        Language::CSharp => "C#",
        Language::Go => "Go",
        Language::Java => "Java",
        Language::Kotlin => "Kotlin",
        Language::Lua => "Lua",
        Language::Php => "PHP",
        Language::Ruby => "Ruby",
        Language::Rust => "Rust",
        Language::Swift => "Swift",
        Language::Toml => "TOML",
        Language::Xml => "XML",
        Language::Ini => "INI",
        Language::Dockerfile => "Dockerfile",
        Language::Makefile => "Makefile",
        Language::Latex => "LaTeX",
        Language::Hcl => "Terraform",
        Language::Dart => "Dart",
        Language::GraphQl => "GraphQL",
        Language::PowerShell => "PowerShell",
    }
}

/// Where a text's tokenizing stands after some lines: the parser's state and
/// the open scopes. Clone and Send, so the cache keeps it between jobs.
#[derive(Clone, Debug)]
pub struct Resume {
    parse: SendState,
    scopes: ScopeStack,
    /// What the state weighs (see [`Resume::weight`]), measured when a job
    /// ends: measuring it costs about its size.
    weight: usize,
}

/// A [`ParseState`] that may change threads: the one value the `unsafe impl`
/// below covers, so a field added to [`Resume`] (an `Rc`, a pointer) is not
/// made `Send` with it.
#[derive(Clone, Debug)]
struct SendState(ParseState);

// SAFETY, checked against `syntect` 5.3.0, `onig` 6.5.3 and `onig_sys`
// 69.9.3 (which are pinned in Cargo.toml with `=`, so a move of any of them
// is an edit somebody reads this again for):
//
// - The only part of a `ParseState` that is not `Send` is the `Region` in a
//   `StateLevel`'s `captures` (`Option<(Region, String)>`): `onig::Region`
//   holds an `OnigRegion` whose `beg` and `end` arrays and `history_root`
//   tree are raw pointers. (`onig` declares `Regex` `Send` and `Sync`, and
//   leaves `Region` alone.)
// - Nothing else reaches them. `Region::clone` calls `onig_region_copy`,
//   which allocates new `beg` and `end` arrays and deep-copies the history
//   tree, so a clone shares nothing; `Drop` calls `onig_region_free`, which
//   frees what that region alone owns. There is no reference count, no
//   cache and no thread-local in either, and the C allocator may free on a
//   thread other than the one that allocated. A stored region is always a
//   clone of the parser's working one (`perform_op` stores
//   `regions.clone()`), so no region in a state is one a search is still
//   writing to.
// - What a search reads is not in the state: compiled patterns live in the
//   `SyntaxSet` (a `OnceCell`, shared by `&`), and the states name contexts
//   by index. A compiled `Regex` is read-only in a search, and `onig` makes
//   them under its own lock.
// - It is never shared between threads at once: `SendState` is not `Sync`
//   (it has no `unsafe impl Sync`), and a state is held by one thread at a
//   time: a job's result going back to the zone's entity, its state going
//   out with the next job.
unsafe impl Send for SendState {}

/// Only the tests compare states, by what they say (onig compares regions by
/// pointer, so two equal states with captures would differ).
#[cfg(test)]
impl PartialEq for Resume {
    fn eq(&self, other: &Self) -> bool {
        format!("{:?}{:?}", self.parse, self.scopes) == format!("{:?}{:?}", other.parse, other.scopes)
    }
}

impl Resume {
    fn start(syntax: &SyntaxReference) -> Self {
        Self { parse: SendState(ParseState::new(syntax)), scopes: ScopeStack::new(), weight: 0 }
    }

    /// What the state weighs, for the cache's bound: the length of the
    /// parser's debug text, which counts every open context and its captures
    /// (about twice their bytes), as measured when the job that made it ended.
    pub fn weight(&self) -> usize {
        self.weight
    }

    fn measure(&mut self) {
        self.weight = format!("{:?}", self.parse.0).len() + self.scopes.len() * 16;
    }
}

/// One piece of a text to tokenize: the lines from `base` on.
#[derive(Clone, Debug)]
pub struct Work {
    pub language: Language,
    /// The text from `base` on: whole lines (each ending with `\n`), and then
    /// perhaps an incomplete last line (the tail), which is tokenized from
    /// the state and never saved.
    pub text: String,
    /// The offset of `text` in the whole text; always a line start.
    pub base: usize,
    /// How many lines come before `base`.
    pub lines_before: usize,
    /// How many spans the lines before `base` have.
    pub spans_before: usize,
    /// The state at `base`; `None` at the start of the whole text.
    pub resume: Option<Resume>,
}

/// What [`tokenize`] gives back for a [`Work`]. Offsets are in the whole
/// text, not the piece.
#[derive(Clone, Debug, Default)]
pub struct Output {
    /// The spans of the whole lines tokenized.
    pub spans: Vec<CodeSpan>,
    /// Where those lines end: the offset to resume from.
    pub end: usize,
    /// How many lines come before `end`.
    pub lines: usize,
    /// The state at `end`; `None` after a cut (nothing more is tokenized).
    pub resume: Option<Resume>,
    /// The spans of the incomplete last line.
    pub tail: Vec<CodeSpan>,
    /// Where the tail ends: `end` when there is none.
    pub tail_end: usize,
    /// Why it stops short, if it does.
    pub cut: Option<Cut>,
    /// Whether it was told to stop between two lines: the text goes on from
    /// `end` with `resume`, and nothing is cut.
    pub stopped: bool,
    /// How long it ran: what [`TOTAL_TIME`] adds up.
    pub spent: Duration,
}

/// The state at the start of a [`Work`], or why there is none.
fn start_state(grammars: &Grammars, work: &Work) -> Result<Resume, Cut> {
    match &work.resume {
        Some(resume) => Ok(resume.clone()),
        None => grammars.syntax(work.language).map(Resume::start).ok_or(Cut::NoGrammar),
    }
}

/// Tokenize `work`. Never panics, and always within the bounds: see the
/// module's docs.
#[cfg(test)]
pub fn tokenize(grammars: &Grammars, work: &Work) -> Output {
    tokenize_while(grammars, work, &mut || true)
}

/// [`tokenize`], asking `go_on` before each line whether to continue: when
/// it says no, the job ends with the lines it has and the state after them
/// (`stopped`). The clock and the stop flag are the caller's, as values in
/// `go_on` ([`pace`]), so the decision is tested by counting lines.
pub fn tokenize_while(grammars: &Grammars, work: &Work, go_on: &mut dyn FnMut() -> bool) -> Output {
    let started = Instant::now();
    let mut out = guarded(work, || run(grammars, work, go_on));
    out.spent = started.elapsed();
    out
}

/// What a job asks between lines: whether its zone has not told it to stop
/// and its [`SLICE`] is not over. The slice starts now.
pub fn pace(stop: Arc<AtomicBool>) -> impl FnMut() -> bool {
    let started = Instant::now();
    move || !stop.load(Ordering::Acquire) && started.elapsed() < SLICE
}

/// `run`, with a panic in it turned into a cut at the start of `work`. A
/// pattern that fails to compile, or any other bug in a grammar, panics
/// inside the engine; the text is another process's, so it ends the
/// highlight of this text and nothing else.
fn guarded(work: &Work, run: impl FnOnce() -> Output) -> Output {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| {
        log::debug!("highlight: the engine panicked; the text is drawn plain from here");
        Output {
            end: work.base,
            lines: work.lines_before,
            tail_end: work.base,
            resume: None,
            cut: Some(Cut::Failed),
            ..Output::default()
        }
    })
}

fn run(grammars: &Grammars, work: &Work, go_on: &mut dyn FnMut() -> bool) -> Output {
    let mut out = Output { end: work.base, lines: work.lines_before, tail_end: work.base, ..Output::default() };
    let mut state = match start_state(grammars, work) {
        Ok(state) => state,
        Err(cut) => {
            out.cut = Some(cut);
            return out;
        }
    };
    let set = grammars.set();
    let mut names: HashMap<Scope, Box<str>> = HashMap::new();
    let mut at = 0;
    while at < work.text.len() {
        if !go_on() {
            out.stopped = true;
            break;
        }
        // `at` is always the start of a line (0, or just past a newline), so
        // these cannot miss; if one ever did, the text ends there as a cut.
        let Some(rest) = work.text.get(at..) else {
            out.cut = Some(Cut::Failed);
            out.resume = None;
            return out;
        };
        let (piece, complete) = match rest.find('\n').and_then(|newline| rest.get(..=newline)) {
            Some(piece) => (piece, true),
            None => (rest, false),
        };
        let content = piece.strip_suffix('\n').unwrap_or(piece);
        let line_start = work.base + at;
        // The bound is on the line's content: its carriage return and newline are not counted.
        let measured = content.strip_suffix('\r').unwrap_or(content);
        let cut = if out.lines >= MAX_LINES {
            Some(Cut::Lines)
        } else if measured.len() > MAX_LINE {
            Some(Cut::Line)
        } else if line_start + piece.len() > MAX_BYTES {
            Some(Cut::Bytes)
        } else {
            None
        };
        if let Some(cut) = cut {
            out.cut = Some(cut);
            out.resume = None;
            return out;
        }
        // The tail is parsed from a copy: its state is never saved.
        let mut tail_state;
        let line_state = if complete {
            &mut state
        } else {
            tail_state = state.clone();
            &mut tail_state
        };
        match tokenize_line(set, line_state, &mut names, content, line_start) {
            Ok(spans) if complete => {
                out.spans.extend(spans);
                out.lines += 1;
                at += piece.len();
                out.end = work.base + at;
                out.tail_end = out.end;
                // A line may pass the bound by its own spans; the text ends here.
                if work.spans_before + out.spans.len() >= MAX_SPANS {
                    out.cut = Some(Cut::Spans);
                    out.resume = None;
                    return out;
                }
            }
            Ok(spans) => {
                out.tail = spans;
                out.tail_end = work.base + work.text.len();
                at = work.text.len();
            }
            Err(()) => {
                out.cut = Some(Cut::Failed);
                out.resume = None;
                return out;
            }
        }
    }
    state.measure();
    if state.weight() > MAX_STATE {
        out.cut = Some(Cut::Nesting);
        return out;
    }
    out.resume = Some(state);
    out
}

/// One line's spans, offset by `line_start`. The line is parsed with its
/// newline (the set wants one), and without a carriage return before it.
fn tokenize_line(
    set: &SyntaxSet,
    state: &mut Resume,
    names: &mut HashMap<Scope, Box<str>>,
    content: &str,
    line_start: usize,
) -> Result<Vec<CodeSpan>, ()> {
    let trimmed = content.strip_suffix('\r').unwrap_or(content);
    let mut line = String::with_capacity(trimmed.len() + 1);
    line.push_str(trimmed);
    line.push('\n');
    let ops = state.parse.0.parse_line(&line, set).map_err(|error| log::debug!("highlight: a line failed to parse: {error}"))?;
    let mut spans: Vec<CodeSpan> = Vec::new();
    let mut role = role_of(&state.scopes, names);
    let mut from = 0;
    for (pos, op) in &ops {
        let pos = (*pos).min(trimmed.len());
        push_span(&mut spans, from..pos, role, line_start, trimmed);
        from = from.max(pos);
        state.scopes.apply(op).map_err(|error| log::debug!("highlight: a scope operation failed: {error}"))?;
        role = role_of(&state.scopes, names);
    }
    push_span(&mut spans, from..trimmed.len(), role, line_start, trimmed);
    Ok(spans)
}

/// The role of the stack's innermost scopes.
fn role_of(scopes: &ScopeStack, names: &mut HashMap<Scope, Box<str>>) -> Option<CodeToken> {
    let slice = scopes.as_slice();
    let slice = &slice[slice.len().saturating_sub(super::scopes::WINDOW)..];
    for scope in slice {
        names.entry(*scope).or_insert_with(|| scope.build_string().into_boxed_str());
    }
    let names: Vec<&str> = slice.iter().filter_map(|scope| names.get(scope).map(|name| &**name)).collect();
    role_for(&names)
}

/// Add `range` of the line in `role`, joined to the span before it when they
/// touch and agree, and only on a char boundary of the line.
fn push_span(spans: &mut Vec<CodeSpan>, range: Range<usize>, role: Option<CodeToken>, line_start: usize, line: &str) {
    let Some(role) = role else { return };
    if range.start >= range.end || range.end > line.len() || !line.is_char_boundary(range.start) || !line.is_char_boundary(range.end) {
        return;
    }
    let range = line_start + range.start..line_start + range.end;
    match spans.last_mut() {
        Some((last, last_role)) if *last_role == role && last.end == range.start => last.end = range.end,
        _ => spans.push((range, role)),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use brindle_ui::CodeHighlight;

    use super::*;

    /// One grammar set for the whole test binary: it takes a moment to decode.
    fn grammars() -> Grammars {
        static GRAMMARS: OnceLock<Grammars> = OnceLock::new();
        GRAMMARS.get_or_init(Grammars::new).clone()
    }

    fn work(language: Language, text: &str) -> Work {
        Work { language, text: text.to_string(), base: 0, lines_before: 0, spans_before: 0, resume: None }
    }

    fn run_all(language: Language, text: &str) -> Output {
        tokenize(&grammars(), &work(language, text))
    }

    /// Every span of `out` over `text` as the text and role, the tail's too.
    fn roles<'a>(text: &'a str, out: &Output) -> Vec<(&'a str, CodeToken)> {
        out.spans.iter().chain(&out.tail).map(|(range, role)| (&text[range.clone()], *role)).collect()
    }

    fn has(found: &[(&str, CodeToken)], word: &str, role: CodeToken) -> bool {
        found.iter().any(|(text, found)| *text == word && *found == role)
    }

    /// What `CodeHighlight::new` needs of spans: inside the text, on char
    /// boundaries, in order, apart and none empty. Never a newline.
    fn assert_valid(text: &str, out: &Output) {
        let spans = || out.spans.iter().chain(&out.tail).cloned();
        assert!(CodeHighlight::new(text.to_string(), spans()).is_some(), "the spans don't fit the text: {:?}", spans().take(4).collect::<Vec<_>>());
        for (range, _) in spans() {
            assert!(!text[range.clone()].contains('\n'), "a span covers a line break: {:?}", &text[range]);
        }
    }

    /// A job's work goes to the background executor and its output comes back
    /// (the `unsafe impl Send for Resume` above makes that so).
    #[test]
    fn the_grammars_and_a_jobs_values_cross_threads() {
        fn assert_send<T: Send>() {}
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Grammars>();
        assert_send::<Work>();
        assert_send::<Output>();
        assert_send::<Resume>();
        // And does: a state made on one thread continues on another.
        let first = run_all(Language::Rust, "let a = \"x\n");
        let resume = first.resume.clone();
        let out = std::thread::spawn(move || {
            tokenize(&grammars(), &Work { text: "y\";\n".into(), base: 11, lines_before: 1, resume, ..work(Language::Rust, "") })
        })
        .join()
        .expect("the other thread");
        assert_eq!(out.cut, None);
        assert!(has(&roles("let a = \"x\ny\";\n", &out), "y\"", CodeToken::String), "{:?}", roles("let a = \"x\ny\";\n", &out));
    }

    /// The case the `unsafe impl` is about: a state that holds an Oniguruma
    /// region (a Bash heredoc keeps the captured delimiter in a match
    /// region), made on one thread, dropped on another after it was cloned
    /// on a third, and continued from there to the spans of one run.
    #[test]
    fn a_state_holding_a_region_crosses_threads_and_continues_as_the_whole_does() {
        let text = "cat <<EOF\nline one\nline two\nEOF\necho done\n";
        let whole = run_all(Language::Bash, text);
        let split = text.find("line two").unwrap();
        let first = run_all(Language::Bash, &text[..split]);
        let resume = first.resume.clone().expect("a state");
        assert!(format!("{:?}", resume.parse.0).contains("EOF"), "the state holds the heredoc's delimiter: {:?}", resume.parse.0);
        let spare = resume.clone();
        let second = std::thread::spawn(move || {
            let out = tokenize(
                &grammars(),
                &Work { text: text[split..].to_string(), base: split, lines_before: first.lines, resume: Some(resume), ..work(Language::Bash, "") },
            );
            (out, spare)
        })
        .join()
        .expect("the other thread");
        let (out, spare) = second;
        drop(spare);
        let joined: Vec<_> = first.spans.iter().chain(&out.spans).cloned().collect();
        assert_eq!(joined, whole.spans);
        assert!(has(&roles(text, &whole), "line two", CodeToken::String), "{:?}", roles(text, &whole));
    }

    /// Jobs racing to be the first decode the set once, and a set nobody
    /// asked of is not decoded (`agents-code-highlighting` 4.1).
    #[test]
    fn two_jobs_racing_decode_the_set_once_and_an_unused_set_is_never_decoded() {
        let shared = Grammars::new();
        let idle = shared.clone();
        assert!(!shared.is_ready(), "decoding waits for a job");
        let start = Arc::new(std::sync::Barrier::new(3));
        let jobs: Vec<_> = (0..3)
            .map(|_| {
                let (grammars, start) = (shared.clone(), start.clone());
                std::thread::spawn(move || {
                    start.wait();
                    tokenize(&grammars, &work(Language::Rust, "fn a() {}\n"))
                })
            })
            .collect();
        for job in jobs {
            assert!(!job.join().expect("a job").spans.is_empty());
        }
        assert!(idle.is_ready(), "the clones share the one set");
        assert_eq!(shared.decoded.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn every_language_has_a_syntax_in_the_set() {
        let grammars = grammars();
        for language in Language::all() {
            let syntax = grammars.syntax(language).unwrap_or_else(|| panic!("{language:?}: no syntax called {:?}", syntax_name(language)));
            assert_eq!(syntax.name, syntax_name(language));
        }
        assert!(grammars.is_ready());
        let name = |language| grammars.syntax(language).map(|syntax| syntax.name.clone());
        assert_eq!(name(Language::Jsx).as_deref(), Some("JavaScript (Babel)"));
        assert_eq!(name(Language::JavaScript).as_deref(), Some("JavaScript (Babel)"));
        assert_eq!(name(Language::Hcl).as_deref(), Some("Terraform"));
        assert_eq!(name(Language::PowerShell).as_deref(), Some("PowerShell"));
    }

    #[test]
    fn the_retry_limits_are_set_before_the_first_match() {
        // The one way to a pattern is decoding the set, which sets them: a
        // job's `tokenize` reaches it by `start_state` and by `run`.
        Grammars::new().set();
        // SAFETY: both only read a global of the C library.
        let (per_match, per_search) = unsafe { (onig_sys::onig_get_retry_limit_in_match(), onig_sys::onig_get_retry_limit_in_search()) };
        // `c_ulong` is 64 bits on Linux and 32 on Windows.
        #[allow(clippy::useless_conversion)]
        let (per_match, per_search) = (u64::from(per_match), u64::from(per_search));
        assert_eq!((per_match, per_search), (RETRY_PER_MATCH, RETRY_PER_SEARCH));
    }

    #[test]
    fn rust_gets_its_roles() {
        let text = "// note\nfn main() {\n    let s = \"hi\";\n    let n = 42;\n}\nstruct Foo { x: u8 }\n";
        let out = run_all(Language::Rust, text);
        let found = roles(text, &out);
        assert_eq!(out.cut, None);
        assert!(has(&found, "// note", CodeToken::Comment), "{found:?}");
        assert!(has(&found, "fn", CodeToken::Keyword), "{found:?}");
        assert!(has(&found, "main", CodeToken::Entity), "{found:?}");
        assert!(has(&found, "let", CodeToken::Keyword), "{found:?}");
        assert!(has(&found, "\"hi\"", CodeToken::String), "{found:?}");
        assert!(has(&found, "42", CodeToken::Constant), "{found:?}");
        assert!(has(&found, "struct", CodeToken::Keyword), "{found:?}");
        assert!(has(&found, "Foo", CodeToken::Entity), "{found:?}");
        assert_valid(text, &out);
    }

    #[test]
    fn typescript_gets_its_roles() {
        let text = "const x: number = 1;\ninterface A { b: string }\nfunction f(a: A): void { return; }\n// c\n";
        let found = roles(text, &run_all(Language::TypeScript, text));
        for (word, role) in [
            ("const", CodeToken::Keyword),
            ("interface", CodeToken::Keyword),
            ("A", CodeToken::Entity),
            ("function", CodeToken::Keyword),
            ("f", CodeToken::Entity),
            ("number", CodeToken::Constant),
            ("1", CodeToken::Constant),
            ("return", CodeToken::Keyword),
            ("// c", CodeToken::Comment),
        ] {
            assert!(has(&found, word, role), "{word}: {found:?}");
        }
    }

    #[test]
    fn tsx_and_jsx_colour_their_tags() {
        let text = "const App = () => <div className=\"a\">{x}</div>;\n";
        for language in [Language::Tsx, Language::Jsx] {
            let found = roles(text, &run_all(language, text));
            for (word, role) in [
                ("const", CodeToken::Keyword),
                ("App", CodeToken::Entity),
                ("div", CodeToken::Tag),
                ("className", CodeToken::Entity),
                ("\"a\"", CodeToken::String),
            ] {
                assert!(has(&found, word, role), "{language:?} {word}: {found:?}");
            }
        }
    }

    #[test]
    fn javascript_gets_its_roles_on_the_babel_grammar() {
        let text = "const x = 1;\nfunction f(a) { return `t${a}`; }\n// c\nconst el = <b>hi</b>;\n";
        let found = roles(text, &run_all(Language::JavaScript, text));
        for (word, role) in [
            ("const", CodeToken::Keyword),
            ("function", CodeToken::Keyword),
            ("f", CodeToken::Entity),
            ("return", CodeToken::Keyword),
            ("// c", CodeToken::Comment),
            ("1", CodeToken::Constant),
            ("b", CodeToken::Tag),
        ] {
            assert!(has(&found, word, role), "{word}: {found:?}");
        }
    }

    #[test]
    fn python_gets_its_roles() {
        let text = "def f(a):\n    return 'x' + str(a)  # c\nclass A: pass\n";
        let found = roles(text, &run_all(Language::Python, text));
        for (word, role) in [
            ("def", CodeToken::Keyword),
            ("f", CodeToken::Entity),
            ("return", CodeToken::Keyword),
            ("'x'", CodeToken::String),
            ("# c", CodeToken::Comment),
            ("class", CodeToken::Keyword),
            ("A", CodeToken::Entity),
        ] {
            assert!(has(&found, word, role), "{word}: {found:?}");
        }
    }

    #[test]
    fn bash_gets_its_roles() {
        let text = "#!/bin/bash\n# c\nif [ -f x ]; then echo \"hi $x\"; fi\n";
        let found = roles(text, &run_all(Language::Bash, text));
        for (word, role) in [
            ("# c", CodeToken::Comment),
            ("if", CodeToken::Keyword),
            ("then", CodeToken::Keyword),
            ("fi", CodeToken::Keyword),
            ("echo", CodeToken::Constant),
        ] {
            assert!(has(&found, word, role), "{word}: {found:?}");
        }
        assert!(found.iter().any(|(word, role)| word.starts_with("\"hi") && *role == CodeToken::String), "{found:?}");
    }

    #[test]
    fn powershell_gets_its_roles() {
        let text = "# c\nfunction Get-Foo { param($a) Write-Host \"hi $a\" }\n$x = 1\n";
        let out = run_all(Language::PowerShell, text);
        let found = roles(text, &out);
        for (word, role) in [
            ("# c", CodeToken::Comment),
            ("function", CodeToken::Keyword),
            ("Get-Foo", CodeToken::Entity),
            ("Write-Host", CodeToken::Constant),
            ("1", CodeToken::Constant),
        ] {
            assert!(has(&found, word, role), "{word}: {found:?}");
        }
        assert_eq!(out.cut, None);
    }

    #[test]
    fn json_gets_its_roles() {
        let text = "{\"a\": [1, true, null], \"b\": \"x\"}\n";
        let found = roles(text, &run_all(Language::Json, text));
        for (word, role) in
            [("1", CodeToken::Constant), ("true", CodeToken::Constant), ("null", CodeToken::Constant), ("\"x\"", CodeToken::String)]
        {
            assert!(has(&found, word, role), "{word}: {found:?}");
        }
    }

    #[test]
    fn yaml_gets_its_roles() {
        let text = "# c\nkey: value\nlist:\n  - a\n  - \"b\"\nn: 3\n";
        let found = roles(text, &run_all(Language::Yaml, text));
        for (word, role) in [
            ("# c", CodeToken::Comment),
            ("key", CodeToken::Tag),
            ("list", CodeToken::Tag),
            ("\"b\"", CodeToken::String),
            ("3", CodeToken::Constant),
        ] {
            assert!(has(&found, word, role), "{word}: {found:?}");
        }
    }

    #[test]
    fn a_diff_colours_its_removed_and_added_lines() {
        let text = "--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n-old\n+new\n ctx\n";
        let found = roles(text, &run_all(Language::Diff, text));
        for (word, role) in [
            ("-old", CodeToken::Keyword),
            ("+new", CodeToken::Tag),
            ("@@ -1,2 +1,2 @@", CodeToken::Entity),
        ] {
            assert!(has(&found, word, role), "{word}: {found:?}");
        }
        assert!(!found.iter().any(|(word, _)| word.contains("ctx")), "a context line is plain: {found:?}");
    }

    /// The `hcl` risk (design "Risks"): a file with no Terraform block, a
    /// Nomad job, reads well through bat's Terraform grammar: block names,
    /// strings and comments take roles, and nothing is an error.
    #[test]
    fn plain_hcl_reads_well_on_the_terraform_grammar() {
        let text = "# a job\njob \"web\" {\n  datacenters = [\"dc1\"]\n  group \"g\" {\n    count = 1\n  }\n}\n";
        let out = run_all(Language::Hcl, text);
        let found = roles(text, &out);
        assert_eq!(out.cut, None);
        for (word, role) in [
            ("# a job", CodeToken::Comment),
            ("job", CodeToken::Entity),
            ("group", CodeToken::Entity),
            ("\"web\"", CodeToken::String),
            ("\"dc1\"", CodeToken::String),
            ("\"g\"", CodeToken::String),
            ("1", CodeToken::Constant),
        ] {
            assert!(has(&found, word, role), "{word}: {found:?}");
        }
        // The attribute names are the code's own colour, not a block's or a keyword's.
        assert!(!found.iter().any(|(word, _)| word.contains("datacenters") || word.contains("count")), "{found:?}");
        assert_valid(text, &out);
    }

    #[test]
    fn terraform_keeps_its_own_keywords() {
        let text = "resource \"aws_instance\" \"a\" {\n  ami = \"x\"\n}\n";
        let found = roles(text, &run_all(Language::Hcl, text));
        assert!(has(&found, "resource", CodeToken::Keyword), "{found:?}");
        assert!(has(&found, "\"x\"", CodeToken::String), "{found:?}");
    }

    /// Every language tokenizes a short sample without a cut.
    #[test]
    fn every_language_tokenizes_a_sample() {
        for language in Language::all() {
            let text = "x = 1; # y\n// z\nfoo(\"bar\")\n<a href='b'>c</a>\n";
            let out = run_all(language, text);
            assert_eq!(out.cut, None, "{language:?}");
            assert_eq!(out.lines, 4, "{language:?}");
            assert_eq!(out.end, text.len(), "{language:?}");
            assert_valid(text, &out);
        }
    }

    #[test]
    fn a_text_in_one_job_equals_the_text_in_two() {
        let samples: [(Language, &str); 5] = [
            (Language::Rust, "fn a() {\n    /* a\n       b */\n    let s = \"x\n  y\";\n}\nstruct B;\n"),
            (Language::Python, "def f():\n    '''doc\n    more'''\n    return 1\n"),
            (Language::JavaScript, "const a = `x\n${b}\n`;\n// c\nlet d = /re/;\n"),
            (Language::Bash, "cat <<EOF\nline $x\nEOF\necho \"a\n b\"\n"),
            (Language::Markdown, "# T\n\n```rust\nfn a() {}\n```\n\n- item\n"),
        ];
        for (language, text) in samples {
            let whole = run_all(language, text);
            assert_eq!(whole.cut, None);
            let mut starts: Vec<usize> = text.match_indices('\n').map(|(at, _)| at + 1).collect();
            starts.pop();
            for split in starts {
                let first = run_all(language, &text[..split]);
                let lines = first.lines;
                let second = tokenize(
                    &grammars(),
                    &Work {
                        language,
                        text: text[first.end..].to_string(),
                        base: first.end,
                        lines_before: lines,
                        spans_before: 0,
                        resume: first.resume.clone(),
                    },
                );
                let joined: Vec<CodeSpan> = first.spans.iter().chain(&second.spans).cloned().collect();
                assert_eq!(joined, whole.spans, "{language:?} split at {split}");
                assert_eq!(second.tail, whole.tail, "{language:?} split at {split}");
                assert_eq!(second.end, whole.end);
                assert_eq!(second.lines, whole.lines);
                assert_eq!(second.resume, whole.resume, "{language:?} split at {split}");
            }
        }
    }

    #[test]
    fn a_tail_is_tokenized_and_never_saved() {
        let text = "fn a() {}\nlet b";
        let out = run_all(Language::Rust, text);
        assert_eq!(out.end, 10, "the whole lines end at the tail");
        assert_eq!(out.tail_end, text.len());
        assert_eq!(out.lines, 1);
        assert!(has(&roles(text, &out), "let", CodeToken::Keyword));
        assert!(out.tail.iter().all(|(range, _)| range.start >= 10));
        // The saved state is the state after the first line alone.
        let first = run_all(Language::Rust, "fn a() {}\n");
        assert_eq!(out.resume, first.resume);
    }

    #[test]
    fn a_carriage_return_is_no_part_of_a_span_and_changes_nothing_else() {
        let lf = "fn a() {}\nlet b = \"x\";\n// c\n";
        let crlf = lf.replace('\n', "\r\n");
        let a = run_all(Language::Rust, lf);
        let b = run_all(Language::Rust, &crlf);
        assert_eq!(b.cut, None);
        let words = |text: &str, out: &Output| roles(text, out).into_iter().map(|(word, role)| (word.to_string(), role)).collect::<Vec<_>>();
        assert_eq!(words(lf, &a), words(&crlf, &b));
        assert_valid(&crlf, &b);
        assert_eq!(b.end, crlf.len());
    }

    #[test]
    fn an_empty_work_is_nothing() {
        let out = run_all(Language::Rust, "");
        assert_eq!((out.end, out.lines, out.tail_end, out.cut), (0, 0, 0, None));
        assert!(out.spans.is_empty() && out.tail.is_empty());
        assert!(out.resume.is_some());
    }

    // The bounds.

    #[test]
    fn a_block_is_highlighted_up_to_its_2000th_line() {
        let line = "let a = 1;\n";
        let exactly = line.repeat(MAX_LINES);
        let out = run_all(Language::Rust, &exactly);
        assert_eq!((out.cut, out.lines, out.end), (None, MAX_LINES, exactly.len()));
        let over = line.repeat(MAX_LINES + 1);
        let out = run_all(Language::Rust, &over);
        assert_eq!(out.cut, Some(Cut::Lines));
        assert_eq!((out.lines, out.end), (MAX_LINES, exactly.len()));
        assert!(out.resume.is_none() && out.tail.is_empty());
        assert!(out.spans.iter().all(|(range, _)| range.end <= exactly.len()), "nothing past the cut is coloured");
        assert!(!out.spans.is_empty());
        // An incomplete 2001st line is cut as well.
        let tail = format!("{exactly}let");
        assert_eq!(run_all(Language::Rust, &tail).cut, Some(Cut::Lines));
        // The count carries across jobs.
        let out = tokenize(&grammars(), &Work { lines_before: MAX_LINES - 1, ..work(Language::Rust, &line.repeat(3)) });
        assert_eq!((out.cut, out.lines, out.end), (Some(Cut::Lines), MAX_LINES, line.len()));
    }

    #[test]
    fn a_block_is_highlighted_up_to_its_256_kib() {
        let line = format!("{}\n", "a".repeat(MAX_LINE - 1));
        let fits = MAX_BYTES / line.len();
        let text = line.repeat(fits + 2);
        let out = run_all(Language::Python, &text);
        assert_eq!(out.cut, Some(Cut::Bytes));
        assert_eq!(out.end, fits * line.len());
        assert!(out.end <= MAX_BYTES);
        assert!(out.resume.is_none());
        // Across jobs the bound is on the whole text, not the piece.
        let out = tokenize(&grammars(), &Work { base: MAX_BYTES - 5, ..work(Language::Python, "abcdefghij\n") });
        assert_eq!((out.cut, out.end), (Some(Cut::Bytes), MAX_BYTES - 5));
        let out = tokenize(&grammars(), &Work { base: MAX_BYTES - 5, ..work(Language::Python, "abcd\n") });
        assert_eq!(out.cut, None);
        assert_eq!(out.end, MAX_BYTES);
    }

    #[test]
    fn a_line_over_4096_bytes_ends_highlighting_at_that_line() {
        let long = "x".repeat(MAX_LINE + 1);
        let text = format!("let a = 1;\nlet b = 2;\n{long}\nlet c = 3;\n");
        let out = run_all(Language::Rust, &text);
        assert_eq!(out.cut, Some(Cut::Line));
        assert_eq!((out.lines, out.end), (2, 22));
        assert!(!out.spans.is_empty() && out.spans.iter().all(|(range, _)| range.end <= 22));
        assert!(out.resume.is_none());
        // Exactly 4,096 bytes is fine, with its newline or as a tail.
        let ok = "x".repeat(MAX_LINE);
        let out = run_all(Language::Rust, &format!("{ok}\n"));
        assert_eq!((out.cut, out.lines), (None, 1));
        let out = run_all(Language::Rust, &ok);
        assert_eq!((out.cut, out.lines, out.tail_end), (None, 0, MAX_LINE));
        // A tail over it ends the highlight too, after the lines before it.
        let out = run_all(Language::Rust, &format!("let a = 1;\n{long}"));
        assert_eq!((out.cut, out.end, out.lines), (Some(Cut::Line), 11, 1));
        assert!(out.tail.is_empty());
        // The bound is on the content: a carriage return and a newline don't count.
        assert_eq!(run_all(Language::Rust, &format!("{ok}\r\n")).cut, None);
        assert_eq!(run_all(Language::Rust, &format!("{ok}x\r\n")).cut, Some(Cut::Line));
    }

    #[test]
    fn a_line_of_a_megabyte_is_refused_without_looking_at_it() {
        let text = "a".repeat(1 << 20);
        for language in Language::all() {
            let started = Instant::now();
            let out = run_all(language, &text);
            assert_eq!(out.cut, Some(Cut::Line), "{language:?}");
            assert!(out.spans.is_empty() && out.tail.is_empty());
            assert!(started.elapsed() < Duration::from_secs(5), "{language:?} took {:?}", started.elapsed());
        }
        let with_newline = format!("{text}\nlet a = 1;\n");
        assert_eq!(run_all(Language::Rust, &with_newline).cut, Some(Cut::Line));
    }

    /// The contexts of a line of `<div>`s pile up in the parser's state
    /// without a scope for each: the state's weight ends the highlight.
    #[test]
    fn a_state_past_its_bound_ends_highlighting() {
        let text = format!("{}\nlet a = 1;\n", "<div>".repeat(MAX_LINE / 5));
        for language in [Language::JavaScript, Language::Jsx] {
            let out = run_all(language, &text);
            assert_eq!(out.cut, Some(Cut::Nesting), "{language:?}");
            assert_eq!(out.lines, 2, "the work's lines are done, the cut is at its end");
            assert!(out.resume.is_none());
            assert_valid(&text, &out);
        }
        // Real nesting is nowhere near it.
        let deep = format!("{}1{}\n", "[".repeat(90), "]".repeat(90));
        let out = run_all(Language::Json, &deep);
        assert_eq!(out.cut, None);
        assert!(out.resume.is_some_and(|resume| resume.weight() < MAX_STATE / 4));
    }

    /// The most a block can leave is bounded for every language, whatever the
    /// line: either a state under the bound, or a cut.
    #[test]
    fn the_saved_state_is_bounded_for_every_language() {
        let openers = ["[", "{", "(", "<", "<div>", "\"", "`", "/*", "$(", "${", "{{", "<!--", "begin ", "{% if %}", "\\begin{a}", "- "];
        for language in Language::all() {
            for opener in openers {
                let text = format!("{}\n", opener.repeat(MAX_LINE / opener.len()));
                let out = run_all(language, &text);
                assert_valid(&text, &out);
                if let Some(resume) = &out.resume {
                    assert!(resume.weight() <= MAX_STATE, "{language:?} {opener:?}: {}", resume.weight());
                } else {
                    assert!(out.cut.is_some(), "{language:?} {opener:?}");
                }
            }
        }
    }

    // Hostile text.

    /// Text of every kind an agent might send, as one sample per entry.
    fn hostile() -> Vec<(&'static str, String)> {
        let mut noise = String::new();
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        while noise.len() < 24 * 1024 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let code = (seed >> 33) as u32 % 0x3000;
            let ch = char::from_u32(code).unwrap_or('?');
            noise.push(if seed.is_multiple_of(37) { '\n' } else { ch });
        }
        vec![
            ("null bytes", "a\0b\n\0\0\0\n\"\0\"\n".repeat(50)),
            ("only nulls", "\0".repeat(3000)),
            ("closers", "}}}}))))]]]]\n>>>>\n".repeat(100)),
            ("openers", "((((((([[[[{{{{\n".repeat(30)),
            ("quotes", "\"'`\"'`\"'`\n".repeat(200)),
            ("block comments", "/* /* /* \n*/ */\n<!-- --> <!--\n".repeat(60)),
            ("heredocs", "<<EOF\n<<-'X'\n$(( $( `\n".repeat(60)),
            ("controls", "\u{1}\u{2}\u{7}\u{8}\u{b}\u{c}\u{1b}[31m\u{7f}\n".repeat(100)),
            ("multibyte", "\u{1f980}\u{e9}\u{200b}\u{feff}\u{202e}x\n".repeat(200)),
            ("blank lines", "\n".repeat(1500)),
            ("carriage returns", "a\rb\r\rc\r\n\r\n".repeat(200)),
            ("noise", noise),
        ]
    }

    #[test]
    fn hostile_text_in_any_language_gives_spans_that_fit() {
        for language in Language::all() {
            for (what, text) in hostile() {
                let started = Instant::now();
                let out = run_all(language, &text);
                assert_valid(&text, &out);
                assert!(out.end <= text.len() && out.tail_end <= text.len(), "{language:?} {what}");
                assert!(started.elapsed() < Duration::from_secs(20), "{language:?} {what} took {:?}", started.elapsed());
            }
        }
    }

    /// The slowest grammars on the worst line each has (measured over every
    /// language and a few dozen shapes of line; see the design's decision 5):
    /// each finishes in bounded time because Oniguruma's retry limits stop
    /// its searches, which the library offers no other way to interrupt. With
    /// its own defaults one line of 4,096 spaces in the INI grammar took
    /// eighteen seconds.
    #[test]
    fn the_slowest_grammars_on_their_worst_lines_finish() {
        let cases: [(Language, &str); 8] = [
            (Language::Ini, " "),
            (Language::Markdown, "`"),
            (Language::Markdown, "```"),
            (Language::JavaScript, "$"),
            (Language::Lua, "a"),
            (Language::PowerShell, "-"),
            (Language::Makefile, "<!--"),
            (Language::Json, "[["),
        ];
        let lines = 4;
        for (language, unit) in cases {
            let line = unit.repeat(MAX_LINE / unit.len());
            let text = format!("{line}\n").repeat(lines);
            let started = Instant::now();
            let out = run_all(language, &text);
            let took = started.elapsed();
            assert_valid(&text, &out);
            // Measured well under a second a case; unbounded, the first took over a minute.
            assert!(took < Duration::from_secs(10), "{language:?} {unit:?}: {lines} lines took {took:?}");
        }
    }

    /// Review B1: Python strings that open a quote and then repeat a unit
    /// the grammar backtracks on cost seconds a line under the old per-search
    /// limit (a 4,096-byte line of `x = "${${${` took 1.7 to 3.2 s). Under
    /// the limit of 20,000 a line costs well under a second.
    #[test]
    fn hostile_python_lines_finish_under_the_per_search_limit() {
        for opener in ["x = \"", "$x = \""] {
            for unit in ["${", ".{>"] {
                let line = format!("{opener}{}", unit.repeat((MAX_LINE - opener.len()) / unit.len()));
                let text = format!("{line}\n").repeat(4);
                let started = Instant::now();
                let out = run_all(Language::Python, &text);
                let took = started.elapsed();
                assert_valid(&text, &out);
                // 0.14 to 0.19 s a line under the limit of 20,000; 1.5 s a line under the old 200,000.
                assert!(took < Duration::from_secs(2), "{opener:?} {unit:?}: 4 lines took {took:?}");
            }
        }
    }

    /// A job is asked between lines whether to go on, and ends with what it
    /// has when told not to: the state at the end of its last whole line,
    /// from which the text goes on, to the same spans as one run.
    #[test]
    fn a_job_told_to_stop_between_lines_ends_with_a_state_to_go_on_from() {
        let text = "fn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\n";
        let whole = run_all(Language::Rust, text);
        let mut asked = 0;
        let first = tokenize_while(&grammars(), &work(Language::Rust, text), &mut || {
            asked += 1;
            asked <= 2
        });
        assert!(first.stopped && first.cut.is_none());
        assert_eq!((first.lines, first.end), (2, 20), "two lines, each asked about first");
        assert_eq!(asked, 3, "asked before each line, and once more where it stopped");
        let rest = Work { text: text[first.end..].into(), base: first.end, lines_before: first.lines, resume: first.resume.clone(), ..work(Language::Rust, "") };
        let second = tokenize(&grammars(), &rest);
        assert!(!second.stopped);
        let joined: Vec<_> = first.spans.iter().chain(&second.spans).cloned().collect();
        assert_eq!(joined, whole.spans);
        // Told to stop at once, it has done nothing and says so.
        let none = tokenize_while(&grammars(), &work(Language::Rust, text), &mut || false);
        assert!((none.stopped, none.lines, none.end, none.spans.len()) == (true, 0, 0, 0) && none.cut.is_none());
    }

    /// Review S3: a text with more spans than [`MAX_SPANS`] ends at the line
    /// that passes it, so a redraw never builds more runs than that.
    #[test]
    fn a_text_of_many_spans_ends_at_the_bound() {
        let text = "<a<a<a<a<a<a<a<a<a<a<a<a<a<a<a<a<a<a<a<a\n".repeat(1_000);
        let out = run_all(Language::Html, &text);
        assert_valid(&text, &out);
        assert!(out.spans.len() < 2 * MAX_SPANS, "{}", out.spans.len());
        // A hostile text that makes a span a byte reaches it in far fewer than 2,000 lines.
        let dense = "<a ".repeat(1_300) + "\n";
        let out = run_all(Language::Html, &dense.repeat(1_000));
        assert_eq!(out.cut, Some(Cut::Spans), "{} spans, {} lines", out.spans.len(), out.lines);
        assert!(out.resume.is_none());
        // And with the spans of the jobs before counted.
        let few = Work { spans_before: MAX_SPANS - 1, ..work(Language::Rust, "fn a() {}\nfn b() {}\n") };
        assert_eq!(tokenize(&grammars(), &few).cut, Some(Cut::Spans));
    }

    #[test]
    fn a_panic_in_the_engine_is_a_cut_not_a_crash() {
        let w = Work { base: 40, lines_before: 3, resume: None, ..work(Language::Rust, "x\n") };
        let out = guarded(&w, || panic!("a pattern failed to compile"));
        assert_eq!(out.cut, Some(Cut::Failed));
        assert_eq!((out.end, out.lines, out.tail_end), (40, 3, 40));
        assert!(out.resume.is_none() && out.spans.is_empty());
    }

    // The notices.

    /// Oniguruma's copyright and licence, from the `COPYING` of the bundled
    /// source of the locked `onig_sys` 69.9.3 (checked by hand when
    /// `onig_sys` moves; `two-face`'s listing is checked below).
    const ONIGURUMA: &str = "\
Oniguruma LICENSE
-----------------

Copyright (c) 2002-2021  K.Kosako  <kkosako0@gmail.com>
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:
1. Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in the
   documentation and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE AUTHOR AND CONTRIBUTORS ``AS IS'' AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
ARE DISCLAIMED.  IN NO EVENT SHALL THE AUTHOR OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS
OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION)
HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT
LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY
OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF
SUCH DAMAGE.
";

    /// `packaging/grammar-notices.txt` as it is built: what the file says it
    /// is, Oniguruma's licence, then the licence of each embedded grammar
    /// that asks for its notice to be kept (`two-face`'s listing for the
    /// version Cargo.lock names).
    fn grammar_notices() -> String {
        let listing = two_face::acknowledgement::listing();
        let mut out = String::from(
            "\
Third-party notices for syntax highlighting in agent zones
(OpenSpec change agents-code-highlighting).

Brindle's binary contains the Oniguruma regular expression library, compiled
from the C source bundled with the Rust crate onig_sys, under this licence:

",
        );
        out.push_str(ONIGURUMA);
        out.push_str(
            "\n\nBrindle's binary also contains the syntax definitions of the Rust crate
two-face (bat's set), as data, each under the licence of the package it comes
from. Most of the code for generating both theme and syntax dumps along with
the curation of said syntaxes is taken from the bat project
(https://github.com/sharkdp/bat). The licences below are those that ask for
their notice to be kept; they are generated from two-face's listing and held
to it by a test (`regenerate_grammar_notices`, in src/agent/highlight/engine.rs).
",
        );
        for license in listing.for_syntaxes() {
            out.push_str(&format!("\n----------------------------------------\n{}\n----------------------------------------\n\n", license.rel_path.display()));
            out.push_str(license.text.trim_end());
            out.push('\n');
        }
        out
    }

    /// The file ships what two-face lists for the locked version: a
    /// `two-face` update that adds or changes a licence fails here until
    /// the file is regenerated (`cargo test -p brindle regenerate_grammar_notices
    /// -- --ignored`, then commit it).
    #[test]
    fn the_notices_file_holds_every_listed_grammar_licence() {
        let file = include_str!("../../../packaging/grammar-notices.txt");
        assert_eq!(file, grammar_notices(), "packaging/grammar-notices.txt is out of date with two-face's listing");
        let listing = two_face::acknowledgement::listing();
        assert!(!listing.for_syntaxes().is_empty());
        for license in listing.for_syntaxes() {
            assert!(license.needs_acknowledgement(), "{}", license.rel_path.display());
            assert!(file.contains(&license.rel_path.display().to_string()), "{} is missing", license.rel_path.display());
            assert!(file.contains(license.text.trim_end()), "the text of {} is missing", license.rel_path.display());
        }
        // Oniguruma's copyright is first, before any grammar's.
        let oniguruma = file.find("Copyright (c) 2002-2021  K.Kosako").expect("Oniguruma's copyright");
        assert!(file.find("syntaxes/").is_none_or(|first| oniguruma < first));
        assert!(file.contains("BSD") || file.contains("Redistribution and use in source and binary forms"));
        assert!(!file.contains('\r'), "the file is LF, as .gitattributes keeps it");
    }

    /// Rewrites `packaging/grammar-notices.txt` from the listing. Run it
    /// after `two-face` moves, and only after checking the new grammars for a
    /// GPL licence: the listing names only licences that ask for a notice,
    /// and SSH config's grammar became GPL-3.0 upstream in May 2026 (the
    /// pinned set is from before). Design decision 14.
    #[test]
    #[ignore = "rewrites packaging/grammar-notices.txt: cargo test -p brindle regenerate_grammar_notices -- --ignored"]
    fn regenerate_grammar_notices() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/grammar-notices.txt");
        std::fs::write(&path, grammar_notices()).expect("write the notices");
    }

    #[test]
    fn the_cuts_have_their_dump_words() {
        let words: Vec<&str> = [Cut::Lines, Cut::Bytes, Cut::Line, Cut::Nesting, Cut::Failed, Cut::NoGrammar].into_iter().map(Cut::name).collect();
        assert_eq!(words, ["lines", "bytes", "line", "nesting", "failed", "no-grammar"]);
    }
}
